# TrackMania DS Toolkit

**Drive TrackMania DS in your browser, build your own tracks, and look inside the game.**

**[Open the toolkit in your browser →](https://hmatt1.github.io/tmds-toolkit/)**

![A yellow car and the gold medal ghost beside it drive towards a bend in the Desert at sunset, with an orange trail behind the yellow one. The game's own display shows the race time, the speed and a lead of 0.01 seconds at the last checkpoint](docs/images/drive.png)

You need your own game file, **TrackMania DS (USA)**. It never leaves your computer, and nothing has to be installed.

## Three things to try

**1. Beat the gold ghost.** Add your game, pick a race in **Tracks** and press **Drive**. Your drive is stored by itself, and from then on you race your own best.

**2. Build a track.** Press **Build a track**: the next block is in your hand already, a click puts it down, and **Test drive** takes you onto your track.

![The track builder: a road with curves and a checkpoint on a grid of grass, seen from above. The next block lies at its end in a green frame with a tick. On the left are the pictures of the blocks that fit there, above on the right Undo, Redo and a large button Test drive](docs/images/build.png)

**3. Mend one bad corner.** Follow a drive of yours and press **Edit**. Pull at a button press, and the car drives the rest again at once.

![The editor. Below, the buttons of a drive are bars on a timeline, and one press of Right is selected. Above, the new green line goes straight through the finish, where the old, fainter one touched the kerb before it, and the finish is 1.22 seconds earlier](docs/images/editor.png)

## What else it can do

- **Race:** 90 races, 15 platform tracks and 15 puzzles, by keyboard, gamepad or touch, with the game's own physics. [How to drive](docs/guide.md#how-to-drive)
- **Get faster:** [many ghosts](docs/guide.md#many-ghosts) at once, [lines coloured by speed](docs/guide.md#see-where-a-drive-is-fast), and a [physics lab](docs/guide.md#the-physics-lab) that says why the car slid.
- **Show it:** save a race as a [video](docs/guide.md#save-a-race-as-a-video), or a drive as a file for a friend.
- **Look inside:** [every track, block, car, picture, sound and text](docs/guide.md#what-else-you-can-look-at) of the game, and the tracks in your own save.
- **Take it into Blender,** and see your changed block on the track. [3D models](docs/guide.md#take-a-model-into-blender)
- **Make your own blocks and tracks,** and put them into copies of your save and your game. [Blocks of your own](docs/guide.md#blocks-of-your-own)
- **Bring a track of TrackMania Nations Forever** that you have: what fits becomes yours, to build on. [Build a track](docs/guide.md#build-a-track)
- **Teach a computer to drive:** with Python, an AI learns a race by itself, without a ghost to copy. [Training](docs/training.md)

![A Stadium track from above with 2,469 tries of an AI at once: a dense band of lines in yellow, orange and pink lies on the road, and thinner ones fly off it at the bends. Tiny cars are all over it](docs/images/tries.png)

*All 2,469 tries of one training. The later a try, the brighter its line.*

Your game file and your save are never changed. What is exactly as in the game, and what is not: [the list](docs/guide.md#what-is-exact-and-what-is-not).

## For scripts and AI agents

A program can drive, build, compare and edit, too. With [Rust](https://rustup.rs/) and this repository:

```sh
cargo install --path crates/tmds-cli --locked
tmds commands                 # every command; "tmds commands ghosts.get_gaps" explains one
tmds mcp                      # a server for AI assistants (Model Context Protocol)
```

`tmds call`, `tmds run` and `tmds rpc` are for scripts and programs. All of them work without a window, or with `--join` in the desktop app that you have open, while you watch. Start here: **[docs/scripting.md](docs/scripting.md)**.

## Which game file

Only **TrackMania DS (USA)** works: game code `CTRE`, SHA-1 `cb3d7bc711edd63b3a079375bbab719d8f6f1ade`. There are no game files in this project. Everything you see is read from your own copy, on your own computer.

## More

- **[The guide](docs/guide.md):** everything in plain words, with a list of [words you might meet](docs/guide.md#words-you-might-meet)
- **[Something wrong?](https://github.com/hmatt1/tmds-toolkit/issues)** Tell us. That page is public.
- **[On your computer](docs/guide.md#run-it-on-your-computer):** the download for Windows, and the command-line tool
- **For developers:** [how to build and test it](docs/development.md), [how we make sure it's right](docs/guide.md#how-we-make-sure-its-right), [the file formats](docs/formats/inventory.md)
- **[What is new](CHANGELOG.md),** the [roadmap](ROADMAP.md), and [what it doesn't have](docs/backlog.md)

## Licence

[MIT](LICENSE). This is an unofficial fan project. It is not affiliated with or endorsed by the developers or
publishers of TrackMania DS, or by Nintendo. TrackMania and Nintendo DS are trademarks of their respective owners.
