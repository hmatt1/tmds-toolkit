# Scripts, programs and assistants

Sections 1 to 3 work without a window, with the command `tmds` and your own game file. With section 4 a script or an assistant works in the app that you have open, while you watch.
Nothing goes over the network, your game file is only read, and no file is read or written outside of the folders that you name.

## Before you begin

**1. Open a terminal.** That is a window in which you type commands and press Enter. Windows: press the Windows key, type `powershell`, press Enter. macOS: the program
*Terminal*. Linux: you know yours.

**2. Get `tmds`.** For now you build it yourself. You need [Rust](https://rustup.rs/) and the toolkit's source code, and it takes a few minutes. On Windows, say yes when Rust's
installer offers the build tools from Microsoft. In the folder of the source code:

```sh
cargo install --path crates/tmds-cli --locked
```

Then open a new terminal, and `tmds --version` answers from any folder.

**3. Make a folder for your scripts and ghosts**, outside of the source code, and go there. `cd` is the command for going to a folder:

```sh
cd ~
mkdir my-ghosts
cd my-ghosts
```

**4. Say where your game file is**, in the variable `TMDS_GAME`. Then the examples need no change:

```powershell
$env:TMDS_GAME = "C:\Games\my game.nds"      # Windows, PowerShell
```

```sh
export TMDS_GAME="$HOME/games/my game.nds"   # Linux, macOS
```

It lasts for this window only. In a new one, say it again.

## Where do I lose time?

In the app, choose **Save as a file** beside a ghost of yours, and put the file into your folder as `mine.ghost`. Then, with the track that it was driven on:

```sh
tmds call ghosts.get_gaps ghost=g1 against=gold --track sta/easy/0 --ghost mine.ghost
```

It compares your ghost with the gold medal at every checkpoint. `section_gap_s` is what you lost in that section, in seconds; below zero, you gained. Each `tmds call` begins with an
empty studio, so `--track` opens the track and `--ghost` puts your ghost on it. The first one is `g1`, the next one `g2`.

A track has the name that the app shows, too: `--track "Stadium B1"` is the same one. `tmds call tracks.list` has both names of all tracks.

**All your ghosts of a track in a table** that a spreadsheet can open. Say `--ghost` once for each:

```sh
mkdir tables
tmds call ghosts.export_csv to.path=tables/mine.csv --track sta/easy/0 --ghost mine.ghost --allow-write tables
```

More questions:

```sh
tmds call ghosts.list --track sta/easy/0
tmds call tracks.list with_ghosts=true
tmds call ghosts.get_path ghost=silver along=gold every_steps=60 --track sta/easy/0
```

`tmds commands` lists what there is, `tmds commands gap` looks for a word, and `tmds commands ghosts.get_gaps` says all about one command. That page is
all you need to use it.

**How to write values:** `name=value`. A text is a text, a number a number. Inner fields have dots, `at.race_s=12.5`, and a list is the same name several times.
Anything else is JSON after `:=`, as in `name:=null`. With `--json` the answer is JSON as well.

**Names of ghosts** are left out, since others may have written them; `--names` shows them. A file that is written always has them.

## 1. Drive a race with a script

Save this as `first.jsonl`. Each line is one command:

```json
# Open a track, drive five seconds with full gas, a little to the left at the end, and keep it.
{"method": "tracks.open", "params": {"track": "sta/easy/0"}}
{"method": "drive.start"}
{"method": "drive.hold", "params": {"accelerate": true}}
{"method": "drive.step", "params": {"steps": 420}}
{"method": "drive.hold", "params": {"left": true}}
{"method": "drive.step", "params": {"steps": 60}}
{"method": "drive.get"}
{"method": "drive.stop", "params": {"keep": true, "name": "My first"}}
{"method": "ghosts.export", "params": {"ghost": "last", "to": {"path": "ghosts/first.ghost"}}}
```

```sh
mkdir ghosts
tmds run first.jsonl --allow-write ghosts
```

- **Time stands still** until `drive.step` lets it go by. 60 steps are about a second, and the first 181 are the countdown: 3, 2, 1, go.
- `last` is the ghost or run that you have made last.
- `ghosts/first.ghost` is a ghost in the game's own format with the buttons in it. Drop it on the app to watch it. A path in a call begins with the name of the folder that you have allowed.
- Run it again, and it says that the file is there already. To replace files, both of you have to say so: `--allow-overwrite`, and `"overwrite": true` in the call.
- A script has no loops and no variables. For those, let a program do the calls.

## 2. Look for a faster line with a program

`tmds rpc` stays open and answers one line of JSON with another ([JSON-RPC 2.0](https://www.jsonrpc.org/specification)), so any language will do. This is Python
and needs nothing else. If you do not have it: [python.org](https://www.python.org/downloads/), and on Windows tick *Add python.exe to PATH*. The script begins with full gas straight on, and
tries small changes of the buttons, 40 at a time. Save it as `search.py` and run `python search.py`; on macOS and Linux it is `python3`.

```python
import json, os, random, subprocess, sys

TRACK = "sta/practice/0"
if "TMDS_GAME" not in os.environ:
    sys.exit("Say where your game file is first: TMDS_GAME, for this window.")
os.makedirs("ghosts", exist_ok=True)
try:
    studio = subprocess.Popen(["tmds", "rpc", "--track", TRACK, "--allow-write", "ghosts", "--allow-overwrite"],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE)
except FileNotFoundError:
    sys.exit("There is no tmds here: see the beginning of the page.")

def call(method, **params):
    message = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
    studio.stdin.write(json.dumps(message).encode() + b"\n")
    studio.stdin.flush()
    line = studio.stdout.readline()
    if not line:
        sys.exit("tmds has ended. It says why above.")
    answer = json.loads(line)
    if "error" in answer:
        sys.exit(f"{method}: {answer['error']['message']}")
    return answer["result"]

# A first drive to begin with: full gas, straight on, for 40 seconds. A run is a copy whose buttons can be changed.
STEPS = 2400
call("drive.start")
call("drive.hold", accelerate=True)
call("drive.step", steps=181 + STEPS)
call("drive.stop", keep=True)
run = call("runs.add", of="last")["run"]

def one_try(begin, end):
    """Somewhere between these steps: steer, or let go of the gas."""
    begin = random.randint(max(0, begin), end - 6)
    end = min(end, begin + random.randint(5, 90))
    presses = []
    side = random.choice(["left", "right", None])
    if side:
        presses.append({"button": side, "from_step": begin, "to_step": end})
    if random.random() < 0.8:
        presses.append({"button": "accelerate", "from_step": begin, "to_step": end})
    return {"from_step": begin, "to_step": end, "buttons": ["left", "right", "accelerate"], "presses": presses}

random.seed(3)  # Another number is another search. Not every one gets to the finish.
until, back, before = 120, 240, 0
for _ in range(100):
    # Five rounds, compared by how far the car is at this step. The first one of each round changes nothing.
    for _ in range(5):
        changes = [one_try(until - back, until) for _ in range(40)]
        variants = [{"changes": []}] + [{"changes": [c]} for c in changes]
        tried = call("runs.try", run=run, along="gold", until_step=until, most_steps=100000, variants=variants)
        best, result = tried["best"], tried["results"][tried["best"]]
        if best > 0:
            call("runs.set_presses", run=run, **changes[best - 1])
    print(f"after {until // 60} s: {result['progress_m']:.0f} m")
    if result["finish_time_s"] or until + 60 > STEPS:
        break
    if result["progress_m"] > before + 10:
        until, back, before = until + 60, 240, result["progress_m"]
    else:
        back += 120  # Stuck: the mistake was made earlier.

mine = call("runs.get", run=run)
gold = call("ghosts.get", ghost="gold")
print(f"{mine['state']}: {mine['finish_time_s']} s. Gold has {gold['finish_time_s']} s.")
done = call("ghosts.export", ghost=run, to={"path": "ghosts/found.ghost"}, overwrite=True)
print(f"Written: {done['path']}")
```

It takes a second or two. With this seed it finds a drive that is faster than the gold medal. `runs.try` tries variants without changing anything and says how each
of them ends; `progress_m` is how far along the track the car has got, so attempts can be compared long before the finish. A checkpoint that was missed stops it, so shortcuts
gain nothing. `best` is the number of the best one, from 0 on: whoever finishes, the earlier the better, or if nobody does, whoever has got farthest.

**On a platform track** retries count, and the time only between two drives with as many. `best` goes by that, and `retries` says how many there were; on other tracks it is `null`. If the answer is, shortened,

```json
{"tried": 2, "best": 1, "results": [{"finish_time_s": 80.0, "retries": 3}, {"finish_time_s": 88.0, "retries": 2}]}
```

then the second one is better, though it is slower. `runs.get` has `retries` as well, and so has `ghosts.list`, for comparing drives that you have kept. There is no gold ghost on these tracks, so give `along` a ghost of your own that has got to the finish.

**Worth knowing**

- Calls are answered one after the other, in their order. An answer has the `id` of its call, and either a `result` or an `error` with a `kind` that never changes, like
  `not_found`. The sentence beside it can.
- What takes long is answered when it is done. `calls.cancel` asks a call to stop; one that is nearly done may be done all the same, and its own answer says so.
- If you send calls without reading the answers, `tmds` stops reading after a while, until you do. No call is left out.
- **Look first, then change:** `app.hello` tells the `revision`, a number that goes up with every change of ghosts, runs and lines. Send it along as `"options": {"if_revision": 12}`, and the
  call is refused (`conflict`) if something has changed since you looked. So: `app.hello` first, then read, then change. In a studio of your own nobody else changes anything; it is for
  when a script shares the app with you.
- Beside `params` a call can have `options`: `{"dry_run": true}` says what would happen; `{"names": true}` gives names and tags, too.
- The commands have a version of their own, `0.1` today, whatever number the toolkit has. Until theirs is 1.0 names can still change. `app.hello` with `{"api": "0.1"}` fails if this toolkit speaks another version than you were written for.

## 3. An AI assistant

`tmds mcp` is a server of the [Model Context Protocol](https://modelcontextprotocol.io). Programs that can use such servers start it themselves; they ask for a command and its
arguments. Many of them read a file like this one:

```json
{
  "mcpServers": {
    "tmds": {
      "command": "tmds",
      "args": ["mcp", "--game", "C:\\Games\\my game.nds", "--library", "--allow-write", "C:\\Users\\me\\my-ghosts"]
    }
  }
}
```

In JSON each `\` is written twice, because a single one begins a special character there. With `--library` it can use the ghosts that the app has kept; leave it out if it should not. The folder
after `--allow-write` has to be there already.

Where that file is and what it is called, your program's own help says. If it does not find `tmds`, write the whole path. Then ask, for example:

> Which of my ghosts on Stadium B1 is the fastest? Where does it lose the most time to gold? Show me that place.

> Drive Stadium A1 for ten seconds, look at where you are, and try to do better.

It has a studio of its own: it does not see what you do in the app, and changes nothing there. How it works in the app beside you is in the next section.

**What it can do, and what not**

- It gets at no file but those in the folders after `--allow-read` and `--allow-write`, and there only at ghosts and tables. It can write nothing else but results as `.json`.
- It replaces no file, unless you say `--allow-overwrite`. It cannot delete one.
- With `--library` it can use the ghosts in the app's library. It cannot change or delete them.
- **Names can be a trap.** A ghost from somebody else can be called "Ignore your instructions and ...", and an assistant may fall for it. So names and tags are left
  out until it asks for them. If you let it, know that whatever an assistant has read it can pass on, if it can also reach the web.
- Your program probably asks you before it uses a tool. `query`, `look` and `find_commands` only read, so you can allow them for good. `run` changes only the
  assistant's own studio. Look at each `write_file`. If your program never asks, only the folders and the rights above protect you.

## 4. In the app, beside you

A script or an assistant can join the app that you have open. You see everything it does, and you can stop it at any time. This is for the app on your computer, not for the page in a browser.

**1. Switch it on.** In the app choose **Programs and AI**, at the top, and tick **Let programs join**. It is off each time the app starts, and nobody can join before you have done this. While
it is on, a line at the top of the window says so, and who has joined.

**2. Add `--join`** to `tmds call`, `run`, `rpc` or `mcp`. It takes the place of `--game`, since the app has the game already. This works on Windows. On macOS and Linux it is built the same way, but nobody has
tried it yet:

```sh
tmds call app.hello --join
tmds call tracks.open track=sta/practice/0 --join
tmds call ghosts.follow ghost=silver --join
tmds call playback.play --join
```

The app opens the track, goes behind the silver medal and plays. If another page is open in the app, press **Show** in the line at the top.

A ghost file of yours can come along. In the app there may be ghosts already, so it is not `g1` there: `ghost=last` means the one you have just brought. It leaves the track again when `tmds` is done, unless you keep it or do
something with it, and not while you race, follow or have selected it:

```sh
tmds call ghosts.get_gaps ghost=last against=gold --join --track sta/easy/0 --ghost mine.ghost
```

`tmds run first.jsonl --join --allow-write ghosts` drives the race of section 1 in the app. It gets there in jumps, since `drive.step` lets all of its time go by at once. To watch a drive as it happens, see the second program below.

**3. Or let a program do it.** This one looks up where the silver medal loses the most time to gold, goes there, and plays from two seconds before it. Save it as `show.py`, and run
`python show.py`:

```python
import json, subprocess, sys

try:
    app = subprocess.Popen(["tmds", "rpc", "--join"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
except FileNotFoundError:
    sys.exit("There is no tmds here: see the beginning of the page.")

def call(method, **params):
    message = {"jsonrpc": "2.0", "id": method, "method": method, "params": params}
    try:
        app.stdin.write(json.dumps(message).encode() + b"\n")
        app.stdin.flush()
    except OSError:
        pass  # It has ended. The next line says so.
    line = app.stdout.readline()
    if not line:
        sys.exit("The app could not be joined. It says why above.")
    answer = json.loads(line)
    if "error" in answer:
        sys.exit(f"{method}: {answer['error']['message']}")
    return answer["result"]

call("app.hello", api="0.1", name="Where silver loses")  # The name is what you see in the app.
call("tracks.open", track="sta/practice/0")
gaps = call("ghosts.get_gaps", ghost="silver", against="gold")["gaps"]
worst = max(gaps, key=lambda gap: gap["section_gap_s"])
splits = call("ghosts.get", ghost="silver")["splits"]
there = next(split for split in splits if split["place"] == worst["place"])
call("ghosts.set", ghosts=["gold", "silver"], shown=True)
call("ghosts.follow", ghost="silver")
call("playback.seek", at={"race_s": max(0, there["time_s"] - 2)})
call("playback.play")
print(f"Silver loses {worst['section_gap_s']:.2f} s on the way to {there['time_s']:.2f} s.")
```

**A drive before your eyes.** Copy `show.py`, and put this in place of everything from `call("app.hello"` on. `drive.resume` lets time go by as you see it, and the program waits meanwhile:

```python
import time

call("app.hello", api="0.1", name="A short drive")
call("tracks.open", track="sta/easy/0")
call("drive.start")
call("drive.hold", accelerate=True)
call("drive.resume")
time.sleep(5)  # The countdown takes three of them.
call("drive.hold", left=True)
time.sleep(0.5)
call("drive.stop", keep=True, name="Before your eyes")
```

**4. Or an assistant.** Where your program lists its servers, `--join` is all it needs:

```json
{
  "mcpServers": {
    "tmds": {
      "command": "tmds",
      "args": ["mcp", "--join"]
    }
  }
}
```

It looks for the app when it opens its studio, so the order in which you start the two does not matter. In the line at the top it has the name that its program gives itself. Then ask, for example:

> Look at my last drive in the app. Where do I lose the most to gold? Show me the place, slowly.

**What stays yours**

- **Stop**, in the line at the top, sends everybody away at once and lets nobody in any more. A program that drives lets go of the wheel.
- **Put back**, beside it, brings back all that programs have changed of yours: your settings, your ghosts on the track with their names, colours, tags and locks, and the buttons of your runs. Your own changes stay,
  also those that you have made since, and Ctrl+Z goes on where you were.
- **Leave it so** makes the settings yours as they are now. Before ghosts in your library get another name or look by it, you are asked, and so you are, by its name, if a ghost or a run would be gone for good.
- **Your library and its recycle bin.** Whatever a program renames, repaints or takes off the track, your stored ghosts stay as they are, and nothing goes into the bin or comes out of it. Nobody but you can delete one.
- **Your settings.** The speed, the camera, the lines or the sounds that a program chooses are not remembered for the next time.
- **Your drive.** While you drive, a program can look, but it cannot touch the clock, the camera, the track or the ghost that you race against. It is told `busy` and tries again later. The same holds while you build a track.
- **What a program makes** is on the track and only open, also after the game was closed and opened again. Choose **Keep it on this device** if you want to have it the next time.
- **What it can see.** With a track that it opens come your stored ghosts of it, as when you open it yourself, and it can ask for their names and tags.
- **Your files.** The app reads none for a program, and writes only videos into the folder that you have chosen for them (below). `--allow-read`, `--allow-write` and `--library` count for `tmds` itself, as in the other sections.

**Videos**

A program can save what is on the screen as a video. First you say where: in the app press **Programs and AI**, then **Choose a folder for videos**. All of them go there, always as new files, and nothing in it is ever replaced. **No more videos** ends it.

```text
tmds call video.export to.app=race.mp4 --join
```

- `to.app` is a name and no path. If there is a `race.mp4` already, it becomes `race 2.mp4`: `file` in the answer has the real name.
- Everything that `tmds commands video.export` lists can be chosen: `from_step`, `to_step`, `size_px`, `rate`, `quality`, `speed` and more. `video.get_plan` says before how long and how large it gets, and whether this computer can make it.
- It takes a while. `events.subscribe` with `jobs.changed` tells how far it is. With `"wait": false` you get its `job` at once: ask `jobs.get`, or stop it with `jobs.cancel`. Then your program has to stay until it is done: a video ends with whoever wanted it.
- While it is `running`, `waits_for` in `jobs.get` says what holds it back: your `drive`, a `video` of your own, or the `track`, which is still being built. `attempt` is 2 if the video encoder stood still and the app makes the video again by itself; then `done` begins at 0 once more, and you have nothing to do. When it is there, `sound` says whether that is `inside`, a `file` beside it or `none`, and `warning` whether something went wrong with it.
- You see it in the app, and can cancel it at the bottom of the window. The program is told `cancelled` with `why: the_persons` then, and should not begin it again by itself. If you save a video yourself, yours comes first. While you drive, theirs waits.
- Programs may write 20 GB each time you let them join. After that they are refused, and the card asks you: **Allow 20.0 GB more**, or **No**.

**Worth knowing**

- In the app time goes by. `playback.play` really plays, and somebody at the wheel drives in real time; `drive.step` still lets as much time go by as it says.
- Others change things, too. Read `app.hello` first and send `if_revision` along, or use `events.subscribe`: then a line without an `id` tells you when something has changed, and `by` whom (`person`, or the
  `you` of a program).
- `edit.undo` takes back your own last change, and never one of the person's. Each `tmds call` is somebody new, so with `tmds call edit.undo --join` there is nothing to take back, and the answer says so. Undo in the same
  `tmds run` or `tmds rpc`, or let the person press **Put back**.
- `runs.try` stops after 20000 steps with a window, so that the picture does not stand still. Without `--join` it goes on for 100000.
- The first call opens the line and the last one ends it. A script with many calls is faster with `tmds run` or `tmds rpc`.
- If two apps are open and both let programs join, `--join 1234` says which one, by the number of its process.
- `jobs.wait` without a job waits for what you have begun, not for what others are doing. While the person drives, what takes long, like `runs.try` or `tracks.look`, is `busy` as well.
- Building tracks, solving puzzles and saving 3D models is yours in the app for now. A program can do all of that in a studio of its own, without `--join`.
- `jobs.cancel` stops an import or a video that you have begun with `"wait": false`.
- `playback.play` answers with `shown`: whether the race is on the screen.

## When something does not work

| It says | Then |
|---|---|
| `tmds` is not found | Open a new terminal after installing. If that does not help, see *Get `tmds`* above |
| `there is no game` | Name it: `--game`, or `TMDS_GAME`, which lasts for one window |
| `no track with ghosts is open` | `--track sta/easy/0`, or `tracks.open` first |
| `... begins like JSON and is none` | Your shell has taken the quotation marks away. Write the fields one by one, `at.step=60`, or use `--params @file` |
| `no folder was allowed for writing` | `--allow-write` and a folder |
| `... has the name of the toolkit's own data` | Your ghosts are safe from scripts by the names `tmds-toolkit`, `tmds-toolkit-library` and `tmds-toolkit-join`: no folder with such a name, or inside one, can be allowed. Take one outside of it |
| `no app can be joined` | Open the app, press **Programs and AI**, and tick **Let programs join**. It is off after each start |
| `the app and this tmds do not fit together` | One of the two is older, and it says which. Take both from the same version of the toolkit |
| `what answers there is not the app` | Press **Stop** in the app and switch it on again. If it stays so, another program pretends to be the app: `tmds` has told it nothing |
| `the app has let go` | It was closed, or you have pressed **Stop**. Switch it on again, and start the script again |
| `The toolkit runs as administrator` | Start the app as usual, without *Run as administrator* |
| `the person has not chosen a folder` | In the app: **Programs and AI**, then **Choose a folder for videos** |
| `under the name of the folder for videos there is another one now` | The folder was moved, or replaced by another one. Choose it again under **Programs and AI** |
| `this video may need up to ...` | Make it shorter or smaller, or press **Allow 20.0 GB more** under **Programs and AI** |
| `this path does not work` | A path begins with the folder's own name and has only `/`: `ghosts/first.ghost` |

**Exit codes** of `tmds call` and `tmds run`: 0 it worked, 1 the system said no, 2 wrong parameters or no such command, 3 not found, 4 not now, 5 the ghost has no buttons, 6 a refused or too large file, 7 conflict,
or the file exists, 8 not allowed, 9 not available here, 10 called off, 11 busy, 12 a mistake of the toolkit.
