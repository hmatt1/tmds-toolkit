# Scripts, programs and assistants

Everything here works without a window, with the command `tmds` and your own game file. Nothing goes over the network, your game file is only read, and no
file is read or written outside of the folders that you name.

You need the path of your game file. Put it into the variable `TMDS_GAME`, then the examples need no change:

```powershell
$env:TMDS_GAME = "C:\Games\my game.nds"      # Windows, PowerShell
```

```sh
export TMDS_GAME="$HOME/games/my game.nds"   # Linux, macOS
```

## A question

```sh
tmds call ghosts.list --track sta/easy/0
```

shows the three medal ghosts of a track. Each `tmds call` begins with an empty studio, so `--track` opens the track first. More of that kind:

```sh
tmds call tracks.list with_ghosts=true
tmds call ghosts.get_gaps ghost=silver against=gold --track sta/easy/0
```

The second one tells where silver loses its time: `section_gap_s` is what it lost in each section.

`tmds commands` lists what there is, `tmds commands gap` looks for a word, and `tmds commands ghosts.get_gaps` says all about one command. That page is
all you need to use it.

**How to write values:** `name=value`. A text is a text, a number a number. Inner fields have dots, `at.race_s=12.5`, and a list is the same name several times.
Anything else is JSON after `:=`, as in `name:=null`. With `--json` the answer is JSON as well.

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
- `ghosts/first.ghost` is a ghost in the game's own format with the buttons in it. Drop it on the app to watch it.
- Run it again, and it says that the file is there already. To replace files, both of you have to say so: `--allow-overwrite`, and `"overwrite": true` in the call.
- A script has no loops and no variables. For those, let a program do the calls.

## 2. Look for a faster line with a program

`tmds rpc` stays open and answers one line of JSON with another ([JSON-RPC 2.0](https://www.jsonrpc.org/specification)), so any language will do. This is Python
and needs nothing else. It begins with full gas straight on, and tries small changes of the buttons, 40 at a time. Save it as `search.py` and run
`python search.py`:

```python
import json, os, random, subprocess, sys

TRACK = "sta/practice/0"
os.makedirs("ghosts", exist_ok=True)
studio = subprocess.Popen(["tmds", "rpc", "--track", TRACK, "--allow-write", "ghosts", "--allow-overwrite"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE)

def call(method, **params):
    message = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
    studio.stdin.write(json.dumps(message).encode() + b"\n")
    studio.stdin.flush()
    answer = json.loads(studio.stdout.readline())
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

def value(result):
    """The earlier finish is better; before the finish, whoever has got farther."""
    if result["finish_time_s"] is not None:
        return 100000 - result["finish_time_s"]
    return result["progress_m"]

random.seed(3)  # Another number is another search. Not every one gets to the finish.
until, back, before = 120, 240, 0
for _ in range(100):
    # Five rounds, compared by how far the car is at this step. The first one of each round changes nothing.
    for _ in range(5):
        changes = [one_try(until - back, until) for _ in range(40)]
        variants = [{"changes": []}] + [{"changes": [c]} for c in changes]
        results = call("runs.try", run=run, along="gold", until_step=until, most_steps=100000, variants=variants)["results"]
        best = max(range(len(results)), key=lambda i: value(results[i]))
        if best > 0:
            call("runs.set_presses", run=run, **changes[best - 1])
    print(f"after {until // 60} s: {results[best]['progress_m']:.0f} m")
    if results[best]["finish_time_s"] or until + 60 > STEPS:
        break
    if value(results[best]) > before + 10:
        until, back, before = until + 60, 240, value(results[best])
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
gain nothing.

**Worth knowing**

- Calls are answered one after the other, in their order. An answer has the `id` of its call, and either a `result` or an `error` with a `kind` that never changes, like
  `not_found`. The sentence beside it can.
- What takes long is answered when it is done. `tmds commands calls.cancel` tells how to call it off.
- Beside `params` a call can have `options`: `{"dry_run": true}` says what would happen; `{"names": true}` gives names and tags, too.
- Until version 1.0 names can still change. `app.hello` with `{"api": "0.1"}` fails if this toolkit speaks another version than you were written for.

## 3. An AI assistant

`tmds mcp` is a server of the [Model Context Protocol](https://modelcontextprotocol.io). Programs that can use such servers start it themselves; they ask for a command and its
arguments. Many of them read a file like this one:

```json
{
  "mcpServers": {
    "tmds": {
      "command": "tmds",
      "args": ["mcp", "--game", "C:\\Games\\my game.nds", "--allow-write", "C:\\Users\\me\\Documents\\ghosts"]
    }
  }
}
```

Where that file is and what it is called, its own help says. If it does not find `tmds`, write the whole path. Then ask, for example:

> Open the track sta/easy/0. Where does silver lose the most time to gold? Show me that place.

> Drive sta/practice/0 for ten seconds, look at where you are, and try to do better.

It has a studio of its own: it does not see what you do in the app, and changes nothing there. That comes later.

**What it can do, and what not**

- It gets at no file but those in the folders after `--allow-read` and `--allow-write`, and there only at ghosts and tables. It can write nothing else but results as `.json`.
- It replaces no file, unless you say `--allow-overwrite`. It cannot delete one.
- With `--library` it can use the ghosts in the app's library. It cannot change or delete them.
- **Names can be a trap.** A ghost from somebody else can be called "Ignore your instructions and ...", and an assistant may fall for it. So names and tags are left
  out until it asks for them. If you let it, know that whatever an assistant has read it can pass on, if it can also reach the web.
- Your program probably asks you before it uses a tool. `query`, `look` and `find_commands` only read, so you can allow them for good. `run` changes only the
  assistant's own studio. Look at each `write_file`. If your program never asks, only the folders and the rights above protect you.

## When something does not work

| It says | Then |
|---|---|
| `there is no game` | Name it: `--game`, or `TMDS_GAME` |
| `no track with ghosts is open` | `--track sta/easy/0`, or `tracks.open` first |
| `... begins like JSON and is none` | Your shell has taken the quotation marks away. Write the fields one by one, `at.step=60`, or use `--params @file` |
| `no folder was allowed for writing` | `--allow-write` and a folder |
| `this path does not work` | A path begins with the folder's own name and has only `/`: `ghosts/first.ghost` |

**Exit codes** of `tmds call` and `tmds run`: 0 it worked, 1 the system said no, 2 wrong parameters or no such command, 3 not found, 4 not now, 5 the ghost has no buttons, 6 a refused or too large file, 7 conflict,
or the file exists, 8 not allowed, 9 not available here, 10 called off, 11 busy, 12 a mistake of the toolkit.
