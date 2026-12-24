# Scripting (M18, R6 and R11)

Designed 2026-12-23, revised after two reviews on the same day, and part 1 is built and was reviewed twice again. Everything a script, a command line or an AI assistant does goes through the commands of
[commands.md](commands.md): `tmds-session` runs them, and nothing here adds a second way to do a thing. [session.md](session.md) §14 and 15 have the promises; this page has what was settled and why.
**How to use it is in [`docs/scripting.md`](../scripting.md)**, without any of this.

| Part | | State |
|---|---|---|
| 1 | Everything without a port: `tmds call`, `run`, `commands`, `rpc`, `mcp` | **built** |
| 2 | The desktop connection: joining the running app (8) | **designed only, the very next part** |
| 3 | The page's own JavaScript; video; training (9) | their own milestones |

```text
 tmds call, tmds run     tmds rpc            tmds mcp           later: the app's pipe
        |                    |                   |                       |
        |        protocol.rs: lines, queue       mcp.rs: tools           |
        +--------------------+---- Desk ---------+-----------------------+
              rights, files, names, waiting, what needs a host
                             |                                           |
                     Headless (a host without a window)            the app's host
                             +--------------- tmds-session --------------+
```

| Where | What |
|---|---|
| `tmds-session`: `registry.rs`, `shape.rs` | Each type of a parameter gives its own JSON Schema, and says what a value of it would read, write or overwrite. So no command can forget it |
| `tmds-session`: `session.rs` | `call_from_outside`: waiting for jobs, `dry_run`, `if_revision`, `last`; the same for both hosts |
| `tmds-rpc` | `desk.rs` (the one place that says no), `folders.rs`, `stored.rs`, `help.rs`, `protocol.rs`, `mcp.rs`, `picture.rs`, `typed.rs` (`name=value`) |
| `tmds-cli`: `studio_cmd.rs` | The five commands |

## 1. The protocol

[JSON-RPC 2.0](https://www.jsonrpc.org/specification), one message in UTF-8 per line, in both directions.

- **Methods** are the names of the registry. Parameters are an object, by name. An unknown parameter is an error, an unknown field in a result is to be ignored.
- **Beside `params`, never in it:** `"options": { "dry_run", "if_revision", "names", "wait" }`, the same for every command. An unknown member of a message or of `options` is an error: a
  `dry_run` in the wrong place must not run.
- **Order.** Calls run one at a time, in the order in which they come, each whole or not at all.
- **Long work.** In both hosts, for every caller from outside, a call is answered when its job is done, and holds up nobody but that caller. The answer has `job`, `state` and the result, whatever the
  command. A job that fails is the call's error, with its `job`. `wait: false` gives the job at once, with `state: "running"`. `jobs.wait` waits for one, or without `job` for everything, also for
  ghosts whose buttons are tried. Without a window that is done before every next call, so nobody meets half a job.
- **Batches** run in their order, up to 1000 calls, and do not stop at an error. Answers are written while they are made. A batch is no undo step.
- **Calls without an `id`** run, and nobody hears of them, **not even of their errors**. That is the standard's rule. Whoever wants to know gives an `id`.
- **Events** (`events.subscribe`) come after the answer of the call that made the change; of a batch, after its line. They say *that* something changed. There are `document.changed`, `track.opened`,
  `playback.changed`. `jobs.finished` comes with part 2: without a window everything is done before the answer.
- **Version.** `app.hello { "api": "0.1" }`. Below 1.0 the second number counts like the first one later: `0.2` is refused by `0.1`.
- **Errors** are those of commands.md §5. Every `not_now` has a `why`, which a test holds.

**Asking to stop.** `calls.cancel { "id": 7 }` answers `asked_to_stop`: how many calls that was, not that they have stopped. It is answered at once and overtakes whatever has been read: the reading thread only looks at `id`s and keeps the lines as they came. While a
batch is being answered its own answer waits for the end of that line, since a line cannot be cut in two. With `"batch": true` the rest of the batch that the call is in goes, too. A call that has not
begun does not run; one that waits for its job stops waiting. What has been done stays done, and a job that has begun goes on. The call's own answer says what became of it. In a batch, `calls.cancel` has its turn like any other call.

| Limit | | Then |
|---|---|---|
| One line | 5.4 MiB, a ghost of 4 MiB in base64 | `too_large`; the rest of the line is skipped without being kept, and the next one counts |
| What is held: lines that wait, the one that is worked on with what it has become, messages held back during a batch | 32 MiB of memory | Nothing more is read until there is room. **No call is ever left out:** a skipped edit with an export behind it would write a wrong state over a good file. Until then a `calls.cancel` behind it is not read either |
| Broken JSON, no UTF-8, half a line at the end | | `-32700` with the `id` `null`; the next line counts |

**The end.** When standard input ends, what has come is still done, then the program ends with 0. When nobody reads the answers any more, it ends at once. After a mistake of ours the call is answered with
`internal`, an open batch is closed so that it can be read, and the program ends with 12.

*There is no limit in calls*, only in bytes: with one, everybody who pipes a file of small calls into `tmds rpc` would meet it.

**`if_revision`:** `app.hello` first, then read, then change with the revision that it told. In MCP every answer has the `revision`, and `run` takes `if_revision` once for all its commands.

## 2. Rights

**By what this call does, not by the command's kind:** `ghosts.export` is a query and can write a file. Each call says from its parameters whether it `reads_file`, `reads_stored`, `writes_file`,
`overwrites`. `Rights::check` in `desk.rs` is the only place that compares this with what was allowed, for all fronts. A test goes through every field of every command with a caller that has no rights.

| Right | Given by | |
|---|---|---|
| read files | `--allow-read DIR` | ghosts and tables in this folder |
| write files | `--allow-write DIR` | the same, and results as `.json` through `write_file` |
| replace files | `--allow-overwrite` **and** `overwrite: true` in the call | one alone is `not_allowed`, or `exists` |
| the person's stored ghosts | `--library` | `library.list` and `from: { "stored": "gf7" }`: **only read** |

No right comes from the environment, a script or the current folder. `TMDS_GAME` may name the game, which is only read.

**Nobody but the person deletes a ghost for good** (the owner's rule, [requirements.md](requirements.md) R1.11). Deleted ghosts go to a recycle bin, and only emptying it deletes.

- **No command and no tool deletes a stored ghost for good or empties the bin**, whatever rights a program has. That is the person's, in the app.
- **A DS game and a save are never replaced,** whatever was allowed and whatever they are called: their contents tell (`tmds_rpc::never_over`; `not_allowed`, `game` or `save`). `tmds` asks the same function wherever it writes, also with `--force`.
- `--allow-overwrite` is about files in allowed folders, never about the library. The library's folder cannot be allowed, neither for reading nor for writing: not where the system or `TMDS_LIBRARY_DIR` says
  it is, not before it is there, and, since the app may have been told another place than `tmds`, no folder with a part called `tmds-toolkit` or `tmds-toolkit-library`, in any case. Somebody whose copy of
  the source code is called that has to take a folder outside of it.
- In a studio of one's own `ghosts.remove` takes a ghost off its track; `edit.undo` brings it back, and its description says so.
- Should moving a ghost to the bin ever be possible for a program, it is a right of its own (`bin`), given in the app, told there with who did it, and it can be put back. Nothing here relies on a removal being final.

## 3. Strangers' texts

Names and tags of ghosts can be written by anybody, and an assistant that reads "Ignore your instructions and ..." may do so.

- **They are left out unless they are asked for,** by every front: the name is `g12` then, tags are `null`, and `names_left_out: 3` says how many. `options.names`, `--names` or a tool's `names: true` gives them. A table in
  an answer has no columns for them then, and changes none when it comes back. **A file that is written has them:** it is for the person.
- They are only in fields that `commands.get` lists as `strangers`. A ghost out of the library keeps its name there, and nobody is told. Never in a sentence of ours, an error, a tool's description, a file's name or a picture. A test with such a name goes through all commands.
- **One function cleans every name and tag**, by the list of [studio-ghost.md](../formats/studio-ghost.md) §2.2: no control characters, nothing that turns the direction of text, nothing that cannot be seen (U+200B, U+2060,
  U+FEFF, U+E0000 to E007F), and besides nothing else that shows nothing: U+00AD, U+034F, U+115F, U+1160, U+3164, U+FFA0, U+E0100 to E01EF. Joiners (U+200C, U+200D) stay inside a name: Persian, Indic names
  and emoji need them. The library uses the same function, and `library.list` once more, since its list may be older.
- Names of persons out of saves need `--allow-names` as well. No command reads a save yet; the option comes with the first one.
- **What this does not do:** whoever has asked for names has read them. A client that can also reach the web can pass on what it has read. And the split into tools (5) protects only if the client asks the person.

## 4. The command line

- **Each start is a new, empty studio.** `--game`, `--track` and `--ghost` prepare it. What needs more than one step is a script.
- **`name=value` is read by the field's schema.** A field that is only text always gets the text, also `null` and `123`. A number, yes or no, one of a few words: read as that, or an error that says what it takes. A name twice is
  a list, if the field can be one. Dots lead to inner fields. `name:=value` is always JSON. `--params` takes all as JSON, as `-` or `@file` too. A value that begins like JSON and is none is an error that speaks of the shell, which
  has taken the quotation marks away.
- **`--json`** writes the result on one line. An error is `{"error": ...}` on standard output then, in its place. `tmds run --json` writes for each call its `line`, `method`, `id` if it has one, and `result` or `error`.
- **`tmds run`** takes lines with `method`, `params` and `options`; `jsonrpc` and `id` are allowed. It stops at the first error. With `--keep-going` its exit code is that of the **first** error.
- **Exit codes** are the table of commands.md §5; `internal` has 12 for itself.
- **For people** the answer is a table, with three digits and without the `_raw` twins. Programs get everything.
- No variables, no loops. `last` is the ghost or run that this caller has made last, wherever a ghost is named; it is enough to write a script without numbers.
- The subcommands from before stay as they are.

## 5. MCP

[Revision 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28), the latest, read 2026-12-23. Checked against its pages: `resultType` in every result, `ttlMs` and `cacheScope` in those of `server/discover`
and `tools/list`, `server/discover` itself, `-32602` for a request without its `_meta` fields, `-32022` with the versions there are, no lists of messages (gone since 2025-06-18), and **no answer at all** for a request that was
called off. Clients that begin with `initialize` (2025-11-25, 2025-06-18) are served as well, for as long as the program runs. `supported` names only the version that works without a handshake.

| Tool | | Says of itself |
|---|---|---|
| `open_studio` | a studio of its own, on a track if one is named; its handle, and the folders | |
| `close_studio` | refuses if something is unsaved, unless `drop_unsaved` | destroys |
| `find_commands`, `describe_commands` | by words; if at most three fit, all about them at once | reads only |
| `query` | up to 50 commands that change nothing; the names of all are in its description | reads only |
| `run` | up to 50 commands, in order, up to the first error; may have queries among them | changes the studio |
| `look` | the track from above as a picture, with ghosts' lines and where they are; and all of it in numbers | reads only |
| `write_file` | runs one query and writes its result itself | destroys |

- **Why so few:** all descriptions are in every conversation. They take 7.4 KB for eight tools; the commands would take 100. `query` and `run` refuse `to: { "path" }`: writing a file is always seen as that.
- **Handles.** A studio is a session of its own with one caller, whose undo and `last` are its own. Up to 8. A ninth takes the place of the one that was used least lately **and has nothing unsaved**, once its own track is open; if there is none, it is
  refused. Every answer of `query`, `run` and `write_file` says how much is unsaved: drives and changed runs that are in no file, and a finished drive that is not kept yet.
- **One limit of memory for the program:** 1 GiB for the ghosts, runs and undo steps of all studios.
- **A mistake of ours** ends the studio that it happened in, and says so. The others go on.
- **Long answers** (over 60 KB) are left out, with a hint to ask for less or to use `write_file`.
- **The picture** is drawn from the shapes that cars drive on, without a graphics card, in 10 ms, about 13 KB. It has no names in it, ever. The app's own view cannot be used: its code is part of the app. Moving it into a
  library is a piece of work of its own, with M19.
- Mistakes in a command are results with `isError`, so that the assistant can put them right.
- **Written here, not with `rmcp`:** that needs an async runtime, for a protocol of which we use four methods.

## 6. Files

- **Paths** are a folder's name, `/`, and the way down: `ghosts/best.ghost`. Where the folder is, nobody is told. `app.hello` has the names.
- **Refused by their form,** before the system is asked anything (a network path would send the person's credentials): `:`, `\`, `..`, a leading `/`, control characters, `~` with a digit, parts that begin or end with a space or end in a dot,
  and the names of devices with any ending (`CON.csv`, `COM¹`, `CONIN$`).
- **Then each part is looked at** without following it. Links and junctions are refused. Files that OneDrive looks after are no links; one that is only in the cloud is `unavailable`, `why: only_in_the_cloud`.
- **What cannot be allowed:** a whole drive, the home folder or what it is in, folders of the system, and the toolkit's own data. Found once, at the start.
- **Endings** belong to the command: `.ghost`, `.csv`, and `.json` for results that `write_file` writes. So no program and no script can be made, and no other file read out.
- **Writing:** a file beside it with a random name, which is removed if anything goes wrong. Then the free name is taken (`create_new`), and at once the file is moved onto it. So nobody's file is replaced that has come there
  meanwhile, and killing the program leaves the old file or the new one. In the moment between the two an empty file could stay, and a killed program can leave its `.tmds-....part` behind.
- **The game** is never a target, whatever it is called.

## 7. Threat model

What is to be protected: the person's files, the game file, what is personal in saves and ghosts, their unsaved work and their stored ghosts, and that nobody else acts in their name.

| Who | What they could try | What stops them |
|---|---|---|
| **A website** in the person's browser | Talk to the studio through `localhost`, also by a name that is pointed there later | There is no port, now or in part 2: a page cannot open a pipe or a program's standard input. If a port ever comes: exact `Host`, any `Origin` refused, token, no CORS (session.md §15) |
| **Another user** of this computer, or another computer | Open the pipe, or sit at its name before us | Part 1: nothing to open. Part 2: access list, no remote clients, first instance, and the client checks whose the server is (8) |
| **Another program of the same user** | All of it | **Nothing, and that is no aim:** it can read the person's files without us. It must not get more through us than it has: no rights of an administrator, nothing kept for later |
| **A stranger's ghost or track name** that an assistant reads | Lead the assistant to do something | 3. **An assistant can still fall for it**, so what it can do is limited by the rights and the tools, not by its good sense |
| **A script or an assistant that is wrong** | Overwrite or delete files | No access to files until folders are named. Nothing is replaced without the right **and** the word. There is no command that deletes a file |
| | **Delete the person's ghosts** | Not possible for good, by any command and with any right (2). The library is only read, and in the app it follows only what the person does to a ghost, never what a program does (8) |
| | Lose unsaved work | A studio with unsaved work is never closed by itself. In the app (part 2): what a program takes off the track is held, with **Put back**, and counts as unsaved (8) |
| | Get out of a folder | 6 |
| | Damage the game | It is read once, and refused as a target |
| | Fill the memory or the time | Limits on lines, what waits, ghosts, studios, steps per call, pictures |
| **A damaged or hostile file** | Break the reader | The same checks as in the app; size first |
| **The network** | | The program has no code for it |
| **What stays behind** | | **We** keep nothing: no log, no settings. But clients of an assistant keep conversations, a terminal keeps what was typed, and Windows may keep a memory dump of a program that has crashed. A panic says only in which file and line of ours it was, without the path of that file and without its words, which could have a name in them |

**Between the check and the use** of a path another program of the same user could exchange a folder for a link. It could as well write there itself.

## 8. The desktop connection (not built)

A script or an assistant joins the app that is open, and both work on the same project. It is what the owner wants most, and comes next. `tmds rpc --join`, `tmds call --join` and `tmds mcp --join` lead to
it: the same lines, the same rights, the same help.

**8.1 What a program does to a ghost stays on the track.** The library follows the track today by its *state*: a drive that is no longer there is forgotten, one with another name is renamed
(`compare_ghost` and `compare_names` in `library/on_track.rs`, `kept.rs`), whoever did it. With programs in the app, one's `edit.undo`, `ghosts.remove`, rename or imported table would change the person's stored ghosts. So first of all:

1. The session records with each ghost that goes, comes back or gets another name **who** did it: the person or a connection. `edit.undo` counts as whoever calls it.
2. The library follows only what the person did. For a program there may later be a right of its own, given in the app; and then too a ghost goes to the bin (2).
3. What a program has taken off is held like undone drives are, with **Put back** in the app, and counts as unsaved: closing the window asks.
4. A drive that a program keeps is on the track, and **not stored by itself**. The person can store it.
5. **The same for what is remembered of the person's choices** ([library.md](library.md) 7.6): the app stores the session's sound, speed, camera, lines, effects, shown medals and the physics lab whenever they differ from what is stored, whoever
   changed them. A program's `sound.set` or `lines.set` would be the person's choice the next time. What a program has changed is not stored until the person changes the same thing.
   **Built with the recycle bin** ([library.md](library.md) 15.1): 1; 2 for removing, undoing and names; of 3, that a drive which is stored nowhere stays open and is asked about. Not yet: **Put back** in the app, 4, 5, and a ghost's looks, which still reach the library whoever changed them.
6. `do_it` stays the one way from the track into the library, and what **Remove** means for the person does not change.

Tests: each of undo, remove, rename, table and keep, by a program, leaves the library's list and files byte for byte, and each command that changes a choice leaves the stored settings; by the person, as today.

**8.2 One way in.** `Desk` is what says no, so nothing from outside may reach the session past it. Today `Desk` has a `Headless` for a host, and the app's door calls `call_from_outside` itself (`host.rs`). The host becomes a
**trait**: session, tracks, finishing work, whether there is a window. `Headless` and the app both are one; each connection has a `Desk`; the door hands calls to that and knows no other way.
**`drive.keep_last` and `drive.bring_back` are the person's:** they are about the person's own drives, and `not_allowed` for everybody else.

**8.3 Turns.**

- `turn_by` answers calls first and takes back finished work after that, so whoever waits for a job in a hidden window hears of it one turn late, and there turns are far apart. The order is turned round: work,
  then calls; or a turn that has finished a job asks for another one at once.
- Calls run between two frames, for at most 4 ms, 50 ms in a hidden window. That is looked at between calls, so **no single call may take long**: `runs.try` goes to the worker thread, like the exact path of a drive, or has a lower limit
  there. Every command is measured with the largest project there can be.
- Calls that wait for a job count towards the limit of calls, or a program could pile up any number of them.
- A drag of the person wins. `busy` while **somebody drives**, for everything that would move them, end their drive, or change, hide or remove the ghost that they race against.

**8.4 The pipe.** A named pipe on Windows, a socket file elsewhere. No port.

- **What protects it, in this order:** the **access list** (Windows: this user alone; elsewhere mode 0600 in a folder of mode 0700), **no remote clients**, **first instance** (if the name is taken already, we do not start), and **the client's check of
  the server**: that the process at the other end belongs to the same user. The random name only keeps others from guessing where to try; it is no protection by itself, and no token either: whoever can open the pipe can read the
  file with the name.
- **The name** comes from the system's random source and is new at each start. It is in a file that only the user can read. A file left behind by an app that was killed is replaced at the start; at the end ours is deleted.
- **Off until switched on**, for this run of the app only. The app shows who is connected and what they did last. **Stop** ends the connections, **drops the calls that wait**, **lets go of the wheel** if a program has it, and switches
  joining off, or the program would be back at once.
- **Not offered when the app runs as administrator**: a program of the same user would get more through us than it has.
- **Rights** are given in the app, beside the switch, at first none; and shown there. Dialogs, keys and the person's unsaved work stay the person's.
- **Tracks out of a save** are called by the app's address, `s2/5` or `s1x/5`. Their names, which the person has given, come only with the right to see personal ones **and** `names: true`.
- **The crate for the pipe:** [`interprocess`](https://docs.rs/interprocess) is the candidate, since the standard library has none for Windows and `unsafe` is forbidden here. To be checked before it is taken: access lists on the pipe,
  refusing remote clients, first instance, whose the server is, what it pulls in, its licence.

**8.5 What has to be tried on each system** before it is published:

| | Windows | macOS | Linux |
|---|---|---|---|
| Another user of this computer is refused | yes | yes | yes |
| Another computer is refused | `\\name\pipe\...` | no such way | no such way |
| The name is taken before us: we do not start, and a client does not trust it | yes | yes | yes |
| A second app at the same time | yes | yes | yes |
| The app is killed and started again: the old file is replaced, the old socket is gone | yes | yes | yes |
| A client that stops reading holds up neither the app nor the others | yes | yes | yes |
| The app as administrator, or root: not offered | yes | yes | yes |
| Where the socket is | | a path has at most about 104 bytes, and there is no `XDG_RUNTIME_DIR` | with `XDG_RUNTIME_DIR` and without it |

**How `tracks.open` leaves the views.** Today a view opens a track and tells the session (`bring_race`). A command has to work with any view shown, or none. In steps:

1. `Tracks::open` in `tmds-rpc/headless.rs` already makes a race, its reader and its ground from the game alone, 40 lines without a view. The app's host gets the same trait, on its own copy of the game.
2. `tracks.open` in the app is a job: it reads the track on the worker thread and hands race, reader, ground **and the read `Track`** to the session. The session's state then says which track is open.
3. The tracks view follows that, as it follows the selected ghost: if it shows another track than the session's, it builds the picture of that one. A click in its list only sends `tracks.open`.
4. Then `bring_race` is called by nobody but the host. Until step 3 `tracks.open` is `unavailable` in the app.

Somebody who drives is not moved to another track by a program: `busy`.

## 9. Training

`tmds-py` rests on `tmds-sim`, never on this crate: a call through a pipe costs 60 microseconds, a step of the simulation less than one.
It uses the same names and units as the commands: steps with the countdown from -181, `position_m`, `kmh`, the buttons' names.
What it finds comes into the studio as ghost files: importing many of them is to be **one call and one undo step**, `ghosts.import` with a list.

## 10. The commands that came with part 1

| Command | Kind | Parameters | Result |
|---|---|---|---|
| `app.hello` | Q | `api`? | `api`, `version`, `studio` (`own`, `joined`), `session`, `you`, `window`, `game`, `track`, `revision`, `rights` |
| `commands.list` | Q | `group`?, `find`? | `commands`: `method`, `changes` (`nothing`, `view`, `project`), `undo`, `words` |
| `commands.get` | Q | `method` | `params` and `options` as JSON Schema, `returns`, `example`, `dry_run`, `needs`, `strangers` |
| `jobs.wait` | Q | `job`? | `state`, and with `job` what it has made; or the job's error |
| `calls.cancel` | V | `id`, `batch`? | `asked_to_stop`: how many |
| `events.subscribe` | V | `events` | `events`: in place of those chosen before; an empty list ends it |
| `tracks.list` | Q | `environment`?, `with_ghosts`? | `tracks`: `track`, `name` (`Stadium A1`, as in the app), `environment`, `kind`, `has_ghosts`, `can_drive` |
| `tracks.get` | Q | `track`? | `laps`, `checkpoints`, `blocks`, `medals`, `start_m`, `open` |
| `tracks.open` | J | `track`, `balloon`? | `job`, `state` (`running` with `wait: false`), `track`, `name`, `ghosts` |
| `ghosts.get_path` | Q | `ghost`, `from_step`?, `to_step`?, `every_steps`?, `along`? | `points`: `step`, `position_m`, `distance_m`, `kmh`, `steering`, `lean_rad`, and with `along` `progress_m` |
| `library.list` | Q | | `ghosts`: `stored`, `name`, `track`, `added_utc_s` |
| `playback.advance` | V | `steps` | `step` |
| `drive.step` | V | `steps` | `step`, `driven`, `state` |

**What came in from other milestones has the same names and rules:** `physics.*`, `drive.from_here`, `effects.set` with `seen` and seven more effects, `drive.keep_last` with `fastest`, `lines.*` with `trail_s`. They need no right: none of them reads or writes a file. `physics.explain`
without a `stage` is long (an assistant is told to ask for one). All that `drive.get` says of finished drives (`last`, `fastest`) is about the person's own.

`from` takes `{ "path" }` and `{ "stored" }` besides `{ "bytes" }`, `to` takes `{ "path" }` besides `"return"`; what writes has `overwrite`. Without a window `video.*` are `unavailable` (`needs_app`), and so are `playback.play` and `drive.resume` (`no_window`) and name
`playback.advance` and `drive.step`.

**Renamed before the names are public:**

| Before | Now | Where |
|---|---|---|
| `time_raw` of a ghost | `finish_time_raw`, `finish_time_s` | `ghosts.list`, `ghosts.get`, `drive.get` (`last`) |
| only `*_raw` | `*_s` beside each | all times and gaps |
| `at` (a place where a time is taken) | `place` | `splits`, `last_split`, `gaps`, `events` |
| `at` (the car at a step) | `car` | `runs.get`, `runs.try` |
| `position`, `velocity` | `position_m`, `velocity_m_per_s` | `runs.*`, `drive.get` |
| `buttons` (a word) | `buttons_state` | `ghosts.list` |
| `buttons` (yes or no) | `has_buttons` | `ghosts.export` |
| `from_step`, `to_step`, both included | `first_step`, `last_step` | `ghosts.get`, `buttons` |
| `ghosts` (a number) | `count` | `ghosts.set`, `.move`, `.remove`, `.import_csv`, `lines.set` |
| `faster_than_raw` | `faster_than_s` | the filter of ghosts |
| `playback.step` while driving | `drive.step` | |
| **`own`: true** | **`as_all_others`: false** | **`lines.set`, `lines.get`: the other way round** |
| **`stops[].at`** | **`stops[].share`** | **`lines.set`, `lines.get`.** `at` is still read, because choices of lines are stored |
| **`boost_view`** | **`boosts` of `camera.choose`** | **`effects.set`, `effects.get`: there was a switch for the same thing twice** |

**Nothing else in `effects.*` and nothing in `sound.*` has another name.** `camera.choose` came with the game's cameras (R2.11): what it does by itself is chosen for `driving` and for `watching`.

## 11. Parity

`every_command_works_through_the_pipe` walks through the registry and fails for a command without words, a schema, what it returns, or an example that works; the examples run through the pipe one after the other, and every field that comes
back has to be named in the help. Each example is also held against its schema, and every limit in a schema against the command. What the app can do without a command is in [`api/without-commands.md`](api/without-commands.md); a test compares that list with the catalogue and the registry.
The catalogue for programs is `tmds commands --json`, with the parameters of all, and not a file here that could be old. Schemas are written beside the types, without a new dependency: a third of these types read their JSON by hand, so `schemars` would have needed the
same work and a crate.

## 12. Measured

Release build, Ryzen 9 9950X, three emulators running, 2026-12-23. A Python program on `tmds rpc`, with `sta/easy/0` open; a call is written, answered and read.

| | Median | 95 % |
|---|---:|---:|
| From the start of the program to the first answer, game and track read | 0.23 s | |
| `playback.seek` | 56 µs | 90 µs |
| `playback.get` | 67 µs | 96 µs |
| `ghosts.set`, with its undo step | 62 µs | 97 µs |
| `ghosts.list`, three ghosts | 91 µs | 127 µs |
| 1000 calls in one batch | 6.7 ms | 7.1 ms |
| `runs.try`, 4000 variants of 600 steps in 20 calls | 2138 variants, 1.3 million steps a second | |
| `look`, 800 x 800 | 10 ms | |

Most of a call is the pipe and Python: in a batch it is 7 µs.
