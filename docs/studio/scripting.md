# Scripting (M18, R6 and R11)

Designed 2026-12-23, revised after two reviews on the same day, and part 1 is built. Everything a script, a command line or an AI assistant does goes through the commands of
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

**Calling off.** `calls.cancel { "id": 7 }` is read and answered at once and overtakes what waits, however much that is: the reading thread only looks at `id`s and keeps the lines as they came. While a
batch is being answered its own answer waits for the end of that line, since a line cannot be cut in two. With `"batch": true` the rest of the batch that the call is in goes, too. A call that has not
begun does not run; one that waits for its job stops waiting. What has been done stays done, and a job that has begun goes on. In a batch, `calls.cancel` has its turn like any other call.

| Limit | | Then |
|---|---|---|
| One line | 5.4 MiB, a ghost of 4 MiB in base64 | `too_large`; the rest of the line is skipped without being kept, and the next one counts |
| What waits | 32 MiB of lines, however many | `busy` for each line that does not fit, at once and with its `id`. Whoever waits for answers never meets it; a long script is for `tmds run`, which reads as it runs |
| Broken JSON, no UTF-8, half a line at the end | | `-32700` with the `id` `null`; the next line counts |

**The end.** When standard input ends, what has come is still done, then the program ends with 0. When nobody reads the answers any more, it ends at once. After a mistake of ours the call is answered with
`internal`, an open batch is closed so that it can be read, and the program ends with 12.

*Not as the review had it:* the queue has no limit in calls. With one, everybody who pipes a file of small calls into `tmds rpc` would have to handle `busy`; what memory costs is bytes.

## 2. Rights

**By what this call does, not by the command's kind:** `ghosts.export` is a query and can write a file. Each call says from its parameters whether it `reads_file`, `reads_stored`, `writes_file`,
`overwrites`. `Rights::check` in `desk.rs` is the only place that compares this with what was allowed, for all fronts. A test goes through every field of every command with a caller that has no rights.

| Right | Given by | |
|---|---|---|
| read files | `--allow-read DIR` | ghosts and tables in this folder |
| write files | `--allow-write DIR` | the same, and results as `.json` through `write_file` |
| replace files | `--allow-overwrite` **and** `overwrite: true` in the call | one alone is `not_allowed`, or `exists` |
| the person's stored ghosts | `--library` | `library.list` and `from: { "stored": "f7" }`: **only read** |

No right comes from the environment, a script or the current folder. `TMDS_GAME` may name the game, which is only read.

**Nobody but the person deletes a ghost for good** (the owner's rule, [requirements.md](requirements.md) R1.11). Deleted ghosts go to a recycle bin, and only emptying it deletes.

- **No command and no tool deletes a stored ghost for good or empties the bin**, whatever rights a program has. That is the person's, in the app.
- `--allow-overwrite` is about files in allowed folders, never about the library. The library's folder cannot be allowed, neither for reading nor for writing.
- In a studio of one's own `ghosts.remove` takes a ghost off its track; `edit.undo` brings it back, and its description says so.
- Should moving a ghost to the bin ever be possible for a program, it is a right of its own (`bin`), given in the app, told there with who did it, and it can be put back. Nothing here relies on a removal being final.

## 3. Strangers' texts

Names and tags of ghosts can be written by anybody, and an assistant that reads "Ignore your instructions and ..." may do so.

- **They are left out unless they are asked for,** by every front: the name is `g12` then, tags are `null`, and `names_left_out: 3` says how many. `options.names`, `--names` or a tool's `names: true` gives them. A table in
  an answer has no columns for them then, and changes none when it comes back. **A file that is written has them:** it is for the person.
- They are only in fields that `commands.get` lists as `strangers`. Never in a sentence of ours, an error, a tool's description, a file's name or a picture. A test with such a name goes through all commands.
- **One function cleans every name and tag**, by the list of [studio-ghost.md](../formats/studio-ghost.md) §2.2: no control characters, nothing that turns the direction of text, nothing that cannot be seen (U+200B, U+2060,
  U+FEFF, U+E0000 to E007F). The app had left the last ones in; that is mended.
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
- **Handles.** A studio is a session of its own with one caller, whose undo and `last` are its own. Up to 8. A ninth takes the place of the one that was used least lately **and has nothing unsaved**; if there is none, it is
  refused. Every answer of `query`, `run` and `write_file` says how much is unsaved: drives and changed runs that are in no file.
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
| **Another user** of this computer | Open the pipe | Part 1: nothing to open. Part 2: access lists |
| **Another program of the same user** | All of it | **Nothing, and that is no aim:** it can read the person's files without us. It must not get more through us than it has: no rights of an administrator, nothing kept for later |
| **A stranger's ghost or track name** that an assistant reads | Lead the assistant to do something | 3. **An assistant can still fall for it**, so what it can do is limited by the rights and the tools, not by its good sense |
| **A script or an assistant that is wrong** | Overwrite or delete files | No access to files until folders are named. Nothing is replaced without the right **and** the word. There is no command that deletes a file |
| | **Delete the person's ghosts** | Not possible for good, by any command and with any right (2). The library is only read |
| | Lose unsaved work | A studio with unsaved work is never closed by itself |
| | Get out of a folder | 6 |
| | Damage the game | It is read once, and refused as a target |
| | Fill the memory or the time | Limits on lines, what waits, ghosts, studios, steps per call, pictures |
| **A damaged or hostile file** | Break the reader | The same checks as in the app; size first |
| **The network** | | The program has no code for it |
| **What stays behind** | | **We** keep nothing: no log, no settings. But clients of an assistant keep conversations, a terminal keeps what was typed, and Windows may keep a memory dump of a program that has crashed. A panic says only where in our code it was, without its words, which could have a name in them |

**Between the check and the use** of a path another program of the same user could exchange a folder for a link. It could as well write there itself.

## 8. The desktop connection (not built)

A script or an assistant joins the app that is open, and both work on the same project. It is what the owner wants most, and comes next.

- **A local pipe, no port:** a named pipe on Windows, a socket file in the user's own runtime folder elsewhere. The same lines, the same `Desk`. `tmds rpc --join`, `tmds call --join` and `tmds mcp --join` lead to it.
- **No token.** Whoever can open the pipe can read a token from the same user's files, so it would protect from nobody. The pipe is open to this user alone (Windows: an access list, no remote clients, first instance;
  elsewhere: mode 0600 in a folder of mode 0700). Its **name is random**, new at each start, in a file that only the user can read: so nobody can sit there before us and be taken for the app.
- **Off until switched on**, for this run of the app only. The app shows who is connected and what they did last. **Stop** ends the connections **and switches joining off**, or the program would be back at once.
- **Not offered when the app runs as administrator**: a program of the same user would get more through us than it has.
- **Rights** are given in the app, beside the switch, at first none; and shown there. Dialogs, keys and the person's unsaved work stay the person's.
- **`ghosts.remove` by a program takes a ghost only off the track**, never out of the library and not into the bin (2). In the app both go through `do_to` in `library/on_track.rs`, the one way there; a program's removal has to be told apart
  by who asked, not by another way.
- Calls run between two frames, for at most 4 ms, 50 ms in a hidden window. A drag of the person wins. Waiting for a job is built already: `host.rs` keeps the call and answers when it is done.
- **The crate for the pipe:** [`interprocess`](https://docs.rs/interprocess) is the candidate, since the standard library has none for Windows and `unsafe` is forbidden here. To be checked before it is taken: access lists on the pipe,
  refusing remote clients, first instance, what it pulls in, its licence.

**How `tracks.open` leaves the views.** Today a view opens a track and tells the session (`bring_race`). A command has to work with any view shown, or none. In steps:

1. `Tracks::open` in `tmds-rpc/headless.rs` already makes a race, its reader and its ground from the game alone, 40 lines without a view. The app's host gets the same trait, on its own copy of the game.
2. `tracks.open` in the app is a job: it reads the track on the worker thread and hands race, reader, ground **and the read `Track`** to the session. The session's state then says which track is open.
3. The tracks view follows that, as it follows the selected ghost: if it shows another track than the session's, it builds the picture of that one. A click in its list only sends `tracks.open`.
4. Then `bring_race` is called by nobody but the host. Until step 3 `tracks.open` is `unavailable` in the app.

What has to be decided there: a track out of a save has no name that a command could say, and somebody who drives is not to be moved to another track by a program (`busy`).

## 9. Training

`tmds-py` rests on `tmds-sim`, never on this crate: a call through a pipe costs 60 microseconds, a step of the simulation less than one.
It uses the same names and units as the commands: steps with the countdown from -181, `position_m`, `kmh`, the buttons' names.
What it finds comes into the studio as ghost files: importing many of them is to be **one call and one undo step**, `ghosts.import` with a list.

## 10. The commands that came with part 1

| Command | Kind | Parameters | Result |
|---|---|---|---|
| `app.hello` | Q | `api`? | `api`, `version`, `studio` (`own`, `joined`), `session`, `you`, `window`, `game`, `track`, `revision`, `rights` |
| `commands.list` | Q | `group`?, `find`? | `commands`: `method`, `kind`, `words` |
| `commands.get` | Q | `method` | `params` and `options` as JSON Schema, `returns`, `example`, `dry_run`, `needs`, `strangers` |
| `jobs.wait` | Q | `job`? | `state`, and with `job` what it has made; or the job's error |
| `calls.cancel` | V | `id`, `batch`? | `cancelled`: how many |
| `events.subscribe` | V | `events` | `events`: in place of those chosen before; an empty list ends it |
| `tracks.list` | Q | `environment`?, `with_ghosts`? | `tracks`: `track`, `environment`, `kind`, `has_ghosts` |
| `tracks.get` | Q | `track`? | `laps`, `checkpoints`, `blocks`, `medals`, `start_m`, `open` |
| `tracks.open` | J | `track`, `balloon`? | `job`, `state`, `track`, `ghosts` |
| `ghosts.get_path` | Q | `ghost`, `from_step`?, `to_step`?, `every_steps`? | `points`: `step`, `position_m`, `distance_m`, `kmh`, `steering`, `lean_rad` |
| `library.list` | Q | | `ghosts`: `stored`, `name`, `track`, `added_utc_s` |
| `playback.advance` | V | `steps` | `step` |
| `drive.step` | V | `steps` | `step`, `driven`, `state` |

`from` takes `{ "path" }` and `{ "stored" }` besides `{ "bytes" }`, `to` takes `{ "path" }` besides `"return"`; what writes has `overwrite`. Without a window `playback.play` and `drive.resume` are `unavailable` (`no_window`) and name
`playback.advance`.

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

**Nothing in `effects.*` and `sound.*` has another name.**

## 11. Parity

`every_command_works_through_the_pipe` walks through the registry and fails for a command without words, a schema, what it returns, or an example that works; the examples run through the pipe one after the other, and every field that comes
back has to be named in the help. What the app can do without a command is in [`api/without-commands.md`](api/without-commands.md); a test compares that list with the catalogue and the registry.
The catalogue for programs is `tmds commands --json`, and not a file here that could be old. Schemas are written beside the types, without a new dependency: a third of these types read their JSON by hand, so `schemars` would have needed the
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
