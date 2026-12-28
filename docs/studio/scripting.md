# Scripting (M18, R6 and R11)

Designed 2026-12-23, revised after two reviews on the same day. Part 1 is built and was reviewed twice again; part 2 is built, and what it does otherwise than it was designed is in 8.6. Everything a script, a command line or an AI assistant does goes through the commands of
[commands.md](commands.md): `tmds-session` runs them, and nothing here adds a second way to do a thing. [session.md](session.md) §14 and 15 have the promises; this page has what was settled and why.
**How to use it is in [`docs/scripting.md`](../scripting.md)**, without any of this.

| Part | | State |
|---|---|---|
| 1 | Everything without a port: `tmds call`, `run`, `commands`, `rpc`, `mcp` | **built** |
| 2 | The desktop connection: joining the running app (8), with `--join` | **built** for Windows; for macOS and Linux written, and not tried yet (8.5) |
| 3 | Videos by a program that has joined the app (8.7) | **built** for Windows, where the app can make them |
| 4 | The page's own JavaScript; training (9) | their own milestones |

```text
 tmds call, tmds run     tmds rpc            tmds mcp
        |                    |                   |
        |        protocol.rs: lines, queue       mcp.rs: tools
        +--------------------+-------------------+
                             |
                       Desk: rights, files, names                       | the program tmds
                 +-----------+-----------+                              |
                 |                       |                              |
        Seat, Headless            join::Joined ---- pipe ----+          |
      (a studio of its own)                                  |          |
- - - - - - - - - - - - - - - - - - - - - - - - - - - - - - -|- - - - - -
                                  join::Server, a thread for each       | the app
                                  protocol.rs: the same lines, queue    |
                                             |                          |
                                  host/door.rs: a Seat for each, on the app's thread
                                             |                          |
                                       tmds-session                     |
```

| Where | What |
|---|---|
| `tmds-session`: `registry.rs`, `shape.rs` | Each type of a parameter gives its own JSON Schema, and says what a value of it would read, write or overwrite. So no command can forget it |
| `tmds-session`: `session.rs` | `call_from_outside`: waiting for jobs, `dry_run`, `if_revision`, `last`; the same for both hosts |
| `tmds-session`: `guests.rs` | What is the person's when programs are in the same project: their choices, their ghosts, their drive (8.1, 8.3) |
| `tmds-rpc` | `desk.rs` (rights and files: the one place that says no), `seat.rs` (a caller's place at a session; it never waits), `join/` (the pipe, both ends), `folders.rs`, `stored.rs`, `help.rs`, `protocol.rs`, `mcp.rs`, `picture.rs`, `typed.rs` (`name=value`) |
| `tmds-app`: `host/door.rs`, `programs.rs` | Calls between two frames; the switch, the line at the top, **Stop**, **Put back** |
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
  `playback.changed`, `jobs.changed`, `jobs.finished` and `rights.changed`. `jobs.changed` says how far a video of the caller's own is (`done` and `of`, in pictures), also while a call waits for it; `jobs.finished` is for a job of theirs that nobody has waited for; `rights.changed` comes when the person allows something in the app, or takes it back (8.7). `document.changed` says `by` whom. In the app they come as soon as something happens, whoever does it; while the clock
  runs, `playback.changed` comes four times a second. A slow reader never makes them pile up: of several about the same thing only the last is held.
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
| save videos in the app | the person, in the app, by choosing a folder (8.7) | `video.export`, into that folder and always as a new file. `rights.app` in `app.hello` |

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
- **A video is not waited for,** as it takes longer than most clients wait for a tool: `video.export` in `run` answers with its `job` at once, `jobs.get` and `jobs.wait` in `query` tell how far it is, and `jobs.cancel` stops it. All of that is there only in the app.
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
| **A website** in the person's browser | Talk to the studio through `localhost`, also by a name that is pointed there later | There is no port: a page cannot open a pipe or a program's standard input. If a port ever comes: exact `Host`, any `Origin` refused, token, no CORS (session.md §15) |
| **Another user** of this computer, or another computer | Open the pipe, or sit at its name before us | Access list, no remote clients, first instance, and the client checks whose the server is (8.4) |
| **Another program of the same user** | All of it | **Nothing, and that is no aim:** it can read the person's files without us. It must not get more through us than it has: no rights of an administrator, nothing kept for later |
| **A stranger's ghost or track name** that an assistant reads | Lead the assistant to do something | 3. **An assistant can still fall for it**, so what it can do is limited by the rights and the tools, not by its good sense |
| **A script or an assistant that is wrong** | Overwrite or delete files | No access to files until folders are named. Nothing is replaced without the right **and** the word. There is no command that deletes a file |
| | **Delete the person's ghosts** | Not possible for good, by any command and with any right (2). The library is only read, and in the app it follows only what the person does to a ghost, never what a program does (8) |
| | Lose unsaved work | A studio with unsaved work is never closed by itself. In the app what a program takes off the track is held, with **Put back**, and counts as unsaved if it is stored nowhere (8.1) |
| | Get out of a folder | 6 |
| | Damage the game | It is read once, and refused as a target |
| | Fill the disk with videos, or put them anywhere | Only into the one folder that the person has chosen, never over a file, and 20 GB each time joining is switched on (8.7) |
| | Fill the memory or the time | Limits on lines, what waits, ghosts, studios, steps per call, pictures |
| **A damaged or hostile file** | Break the reader | The same checks as in the app; size first |
| | Take the wheel, the clock or the picture from the person | `busy` while they drive (8.3). **Stop** ends everything at once |
| **The network** | | The program has no code for it |
| **What stays behind** | | **We** keep nothing: no log, no settings. But clients of an assistant keep conversations, a terminal keeps what was typed, and Windows may keep a memory dump of a program that has crashed. A panic says only in which file and line of ours it was, without the path of that file and without its words, which could have a name in them |

**Between the check and the use** of a path another program of the same user could exchange a folder for a link. It could as well write there itself.

## 8. The desktop connection

A script or an assistant joins the app that is open, and both work on the same project. `--join` in `tmds call`, `run`, `rpc` and `mcp` leads to it: the same lines, the same rights, the same help.

**8.1 What a program does to a ghost stays on the track.** The library follows the track by its *state* (`library/on_track.rs`): a drive that is no longer there is forgotten, one with another name is renamed. So:

1. The session knows of each ghost **who** was the last to make it come or go, and who has named it (`History::hands`). Whichever way: a command, a table, undo, doing again. `edit.undo` counts as whoever calls it.
2. **How the person had it** is held part by part (`before.rs`). A step leaves its number with every value it puts into the document; for each value that a program's step has left, the session holds what the person had there before any
   program came. So it does not matter how often a thing was changed, or whether the steps are still known. It holds for names, looks, locks, lines, the buttons of runs, their recordings, and ghosts that were taken off.
3. **The library follows only what the person did,** by the number of the ghost and not by its file: a program can bring the file of a stored drive, and that is another ghost. Only what `Caller::Person` removes goes into the recycle bin, and only if no
   other ghost there has the same file. What a program removes, or what goes by itself (`Caller::Start`), changes nothing there; names and looks go into the library as the person has them (`persons_name_of`,
   `persons_look_of`).
4. **What a program makes or brings** is on the track and only open: `waits_for_the_person`, also when it was made long ago and the game was closed since. The person has **Keep it on this device**, and it is stored with the name and the looks
   that it has then: from there on it is theirs. A ghost that a program has made and taken off again leaves nothing behind but the step that can bring it back.
5. **Choices** ([library.md](library.md) 7.6): of each choice that a program changes, the session holds what it was before. `Session::persons_choices` is what the app remembers. Whoever changes the same thing in the app has
   chosen it. The open track is one of these: where a program goes is not where the person was.
6. **The recycle bin** ([library.md](library.md) 15). A ghost in it counts as safe: nobody is asked about it. **Put back** brings a ghost onto its track and nothing out of the bin (`is_only_put_back`), nor does it store one. What the person deletes for good is
   held no more either. If they take a ghost out of the bin or the library that a program has off the track, it is that same ghost.
7. `do_it` is still the one way from the library onto the track, and what **Remove** means for the person has not changed.

**Put back** takes back everything that programs have done to what is the person's: choices, looks, names, locks, buttons, and ghosts that were taken off. It is no step. The programs' steps about these things are gone with it, and the person's
own steps find everything as they have left it, so Ctrl+Z goes on from where they were. What a program has made itself stays. What the person has done
since stays as well, also on the same ghost. The track from before is not opened again. The settings always come back; if there is no room for a ghost, everything else is back and that one is named and held on.

**Leave it so** settles the choices. The rest follows if there is nothing to ask. Before stored ghosts get another name, look, tags or lock in the library, the person is asked: *Rename 5 ghosts in your library as well?* **Only on the track** leaves the
library as it is. If something would be gone for good, since no storage and no file has it, it is asked about by the name that the person knows. Until they have answered, all of it is held. When the window is to be closed or everything forgotten, that
question comes first and names what the person has done, then what programs have, then a video that is being saved.

**What the person keeps is theirs at once:** no step of a program is about it any more, so its `edit.undo` cannot take it away. A ghost that is only here for a visit goes with whoever has brought it, but not while it is raced, followed or selected.

**8.2 One way in.** `Desk` has the rights and the files, and sits in the program `tmds`, also in front of the app. In the app each connection has a `Seat`, which has neither: a call that names a file is `not_allowed` there, whoever has sent it. So **the app gives no right to any file**,
and nothing in it has to be chosen or shown about that, but for one thing: where videos go, which it makes itself (8.7). `tmds` reads the file that a call names and sends its bytes, and writes what comes back. `library.list` is read by `tmds` as well.

- A `Seat` never waits. A call is *begun*, and *looked at again* once in a turn if it has started a job. A studio without a window works in between until it is done, the app goes on with its frames.
- `drive.keep_last`, `drive.bring_back` and `drive.set_keys` are the person's: `not_allowed`.
- A mistake of ours in a call is answered with `internal` and ends that connection. The app goes on.

**8.3 Turns.**

- **Work first, then calls** (`Host::turn`, then `Host::serve`): whoever waits for something that is done by now hears of it in the same turn. In a hidden window the next one can be far away.
- Calls run between two frames, for at most 4 ms, 1 ms while the person drives, 50 ms in a hidden window. After an answer its program is given half a millisecond to send the next one: so a program that asks and waits gets a few dozen calls into a frame, not one.
- **No single call may take long.** `runs.try` stops after 20 000 steps with a window, whatever `most_steps` says, and `tried` says how far it got. `tracks.open` takes as long as a click on the track does, and `tracks.look` 10 ms.
- **While the person drives, or is about to,** a program can ask anything, and changes nothing that belongs to the drive: `busy`, `why: driving`, for the clock, the camera, sounds, lines, opening a track, and for the ghost that
  they race against and the one they have taken over. This holds for undo and doing again as well. Other ghosts can still be edited. What takes long is `busy` as well, also if it only looks: `runs.try`, everything that has a run driven, tables, files, `tracks.look`, `physics.explain`, `video.get_plan`, `video.export`, and undo or doing again if a run gets other buttons by that. While they hold the timeline, nobody else moves it (`why: held`).
- The person can take the wheel from a program at any time, and pause or stop its drive.
- Whoever goes calls off what they have not waited for, imports that have begun as well, and lets go of the wheel.
- **A mistake of ours outside of a call** sends all programs away and is said in the card. The person's work goes on.
- `jobs.wait` without a job is about the caller's own work: the person's never ends.

**8.4 The pipe** (`tmds-rpc/src/join/`). A named pipe on Windows, a socket file elsewhere. No port.

- **What protects it, in this order:** the **access list** (Windows: `D:P(A;;GA;;;OW)S:(ML;;NWNRNX;;;ME)`, the owner of the pipe and nobody else, with nothing inherited, and no program of theirs that runs with fewer rights than usual; elsewhere mode 0600 in a folder of mode 0700), **no remote clients**, **first instance** (if the name is
  taken already, we do not start), and **the client's check of the server**: that the process at the other end is the one that the file names. The random name only keeps others from guessing where to try.
  Our client opens the pipe for identification only: whoever is at the other end cannot act in its name.
- **No token is asked of a program, but the app shows one:** a secret that stands in its file and is its first line to whoever comes (`app.here`). Before that has come, and is the right one, a client says nothing at all.
- **The file** (`join/PROCESS.json` among the toolkit's own data) has the name, which is new each time, the number of the process, and the secret. It is always in the user's own folder for such data, whatever `TMDS_LIBRARY_DIR` says: a library
  can be anywhere, also where others may write. It is written when joining is switched on and deleted when it ends. What a killed app has left is taken away by the next one, and a client that cannot get in anywhere passes it over. A file
  goes only if its app is certainly gone. One that cannot be read, or is of another version, stays.
- **Versions.** The first line has the version of the interface and of the toolkit, and it looks the same in every version, as do `format`, `name` and `process` in the file. If the two do not fit, the error says which is the older one and what to
  do. If they fit and one knows more commands, `tmds` passes on what it does not know, and an unknown kind of error keeps its name and its number.
- **Several apps:** each has its file. With more than one, `--join` says so and wants `--join=PROCESS`.
- **Off until switched on**, for this run of the app only. A line at the top of every page says that it is on, who has joined and what they did, in words, also when they are gone again. Its buttons are always the same in the same places, before the text, and it does not go away under the pointer. **Stop** ends the connections, drops the calls that wait, lets go of the wheel, and switches joining off, or
  the program would be back at once. The line stays after that for as long as there is something to put back.
- **Both ends can be ended from outside**, also while they read or write: a client that has stopped reading holds up its own thread, and that ends with **Stop**, too. On Windows the pipe is one that never makes anybody wait, and the waiting is done by us.
- **Not offered when the app runs as administrator**, or a program of the same user would get more through us than it has. It is told by whether the folder `System32\config` can be listed: only an administrator can.
- **At most 8 programs.** Each of them runs one call after the other, so no more than 8 calls ever wait, and the queue needs no limit of its own. Whoever says nothing for 10 seconds after coming is sent away, so that they do not keep a place from others. When a connection ends, its two threads and all they hold
  end with it, however much was still on the way.
- **An app that does not answer** within 10 seconds of somebody joining is reported as that (`busy`, `why: no_answer`).
- **The crate:** [`interprocess`](https://docs.rs/interprocess) 2.4 (0BSD or Apache-2.0), for Windows only and without its async part, since the standard library has no named pipes and `unsafe` is forbidden here. It is used for making the pipe and for whose the
  ends are. Reading and writing is the standard library's: `interprocess` calls an empty pipe a closed one. Elsewhere the standard library has all of it.
- **Tracks out of a save** are not offered: `tracks.open` opens the 90 races and the 15 platform tracks.

**8.5 What has been tried on each system:**

| | Windows | macOS, Linux |
|---|---|---|
| Nothing is there before it is switched on: no pipe, no file | a test | not yet |
| Another program joins, drives, plays, seeks, edits, compares | a test with a second process, and the guide's own examples with the real `tmds` | not yet |
| Another user of this computer is refused | **by the access list; not tried with a second user** | not yet |
| Another computer is refused | **by the pipe's own flag; not tried with a second computer.** Our client takes only names of this computer | no such way |
| The name is taken before us: we do not start, and a client does not trust it | a test | not yet |
| Somebody else answers in place of the app: is told nothing | a test | not yet |
| Another version, older or newer | a test, with something that answers as one would | not yet |
| A program with fewer rights than usual (a browser's page) is refused | **by the pipe's label; not tried with one** | no such thing |
| A second app at the same time | a test | not yet |
| The app was killed: its file goes | a test | not yet |
| A client that stops reading holds up neither the app nor the others, and **Stop** ends it | a test | not yet |
| The app as administrator, or root: not offered | **not tried as administrator** | not yet |
| Where the socket is | | `XDG_RUNTIME_DIR`, else the system's folder for temporary files: a path has at most about 104 bytes. An app that starts takes away the sockets there that nobody listens to, but none younger than ten seconds: that could be one of an app that starts at the same moment |

**8.6 Otherwise than it was designed,** and why:

- **The app gives no rights to files,** but for the folder for videos (8.7), where the design had them given beside the switch. The program that was started with `--allow-write` has them already, given by the same person, and with files on one side only there is one place that says no.
- **`tracks.open` asks the Tracks view**, which opens the track at once, also when another page is shown or none is drawn; the job ends when all its ghosts have been read, also those that are switched off, so that `ghosts.list` has their times right after it; `jobs.wait` without a job waits for that, too. The design had moved the reading of tracks out of the view first. That would have been a larger
  change of the app for the same result, and can still come. The balloons of a track are chosen in the app: naming others is `unavailable`.
- **While the person drives,** a program can still edit ghosts that do not belong to the drive. A list of all that belongs to it (8.3) is what keeps them apart, and a test goes through every command that changes the view.
- **Building, puzzles and 3D models are the person's, for now.** They came after this design, and nobody has thought through yet what it means if a program builds in the project of somebody who builds there, too. So whoever has joined is told `unavailable`
  (`the_persons`) for `build.*`, `models.export`, `drive.start` with `place`, and for `tracks.open` with a puzzle or a track that somebody has built. One place says all of it (`not_for_programs` in `seat.rs`); these commands are not in `commands.list` there, and
  `commands.get` says why. In a studio of its own a program has all of them. **While the person builds,** nothing is opened, played, turned or driven by a program: `busy` (`why: building`). That is about somebody else's track: a program that has made the open track itself, or was let into it, is not kept from anything, and so the rule is never felt where a program works alone. What `tracks.list` says of `can_drive` is what `tracks.open` does there: `false` for puzzles.
- **Finished drives that are stored by themselves** are the person's own and nobody else's (`Wheel::counts`). A ghost file that a program brings is one from elsewhere, and never the person's best; which ghosts are switched on is remembered only from the person's own hand.
- **`tracks.look` is new:** the picture of the tool `look` had to come through the pipe. So everybody has it.
- **`edit.undo` of a program that has gone** is nobody's. **Put back** is the way, and the answer to an `edit.undo` with nothing to undo says so.
- **`connections.*` are no commands.** Who is there, and **Stop**, are the person's and the app's.

**8.7 Videos.** A program that has joined can save the race on the screen as an .mp4: `video.export { "to": { "app": "race.mp4" } }`. The app draws it and writes it.

- **The person says where, and that they may.** On the card of *Programs and AI* they choose one folder, and as long as there is none it is refused (`not_allowed`, `why: no_right`, `right: app.write`). It is remembered (`programs.videos`, [library.md](library.md) 7.6) and counts only
  while joining is switched on. The card always shows it. **Its real place is kept as well,** and before each video it is looked at again, on the thread that writes: if there is another folder under that name by now, or it has become one that nobody may choose, the job ends with `folder_changed`, and nothing is written. **No more videos** takes it away at once, with a video that is on its way, and so does *Forget everything*. It cannot be a whole drive, the home folder, a folder of the system or of the toolkit's own data (6).
- **A program never names a path.** `to` has one field, `app`, and that is a name: no `/` and no `\`, no `:`, no name of a device, nothing that cannot be seen; `.mp4` is added if it is missing. `{ "path" }`, `"return"` and `overwrite` are not there at all. The answer has the name and the size, never the folder.
- **Never over a file.** If the name is taken, the video gets the next free one, `race 2.mp4`, also if the other one came there only while it was made. The answer's `file` is the real name.
- **`rights.app`** in `app.hello` has `write`, and `left_bytes`. It is beside the program's own rights and never mixed with them: a program can have a folder of its own and still nothing in the app. `rights.changed` tells when it is given, taken or more.
- **20 GB each time joining is switched on.** A video counts with what it has in the end. Its sound counts as well where that has to be a file beside it. Before it begins it has to fit with what it may need (`about_bytes`), or it is `not_allowed`, `why: used_up`, with `needed` and `left`, and a sentence that says to make it shorter or smaller or to ask the person. The line at the
  top says so as well, and the card has **Allow 20.0 GB more** and **No**. That goes away with either of them, when a later one fits, and with the folder. Whoever only asks with `dry_run` is refused in the same way, and the person hears nothing of it. An encoder keeps to its number of bits only more or less, so the last one can go a little over.
- **It is a job like others.** The call answers when the file is there, or with `wait: false` at once. `jobs.get` has `done` and `of`, in pictures; the event `jobs.changed` has them too, at most four times a second and only the last one. After the last picture the file is still put together. **`waits_for`** says what holds it back while it is `running`: the person's `drive`, a `video` of theirs, or its `track`, which is still being built; that is told at once. **`attempt`** is 1, or 2 once the encoder has stood still and the app makes the video again by itself: the same job, `done` counts from 0 again, and that is told at once, too. `jobs.wait` without a job waits for it. **Another program's video is `not_found`** for `jobs.get` and `jobs.wait`.
- **Its sound:** `sound` is `inside`, `file` (then `sound_file` has its name) or `none`. If it was wanted and could not be saved, the video is `done` all the same and `warning` says so.
- **`dry_run`** does all the checks and begins nothing. It waits until it is known what this computer can do, as `video.get_plan` does; with `wait: false` `possible` and `sound` are `null` as long as nobody knows.
- **It ends** with `jobs.cancel`, which answers when it is over: `failed`, or `done` if it was finished in that moment; with **Cancel** at the bottom of every page and on the card; with **Stop**; when its program goes; and when the window closes, which asks first. Nothing of it is left then. **If it was the person, the error is `cancelled` with `why: the_persons`: do not begin it again** unless they ask for it. `calls.cancel` only ends the waiting.
- **Nothing that is half done has a video's name.** While it is made it is called `race.mp4.tmds-video-encoding1`. The finished one gets its name in one go, by a second name for the same file. On disks that have no such names, as most USB sticks, Windows gives it the name with
  `StorageFile.RenameAsync` and `FailIfExists`, which is an error if there is something ([Microsoft](https://learn.microsoft.com/en-us/uwp/api/windows.storage.namecollisionoption)). So nothing is replaced, also not what comes there in that moment, and no empty file is made anywhere. The sound beside a silent video goes the same way.
  What a killed app leaves has the long ending, and the next video in the same folder offers to remove it.
- **Every error has a word in `why`,** besides its sentence: `storage_full`, `folder_gone`, `folder_changed`, `cannot_write`, `path_too_long`, `file_too_large`, `exists`, `disk` for whatever else a disk says, `encoder`, `no_encoder`, `graphics`, `not_drawn`, `setting`, `track` and `track_not_built`. It is asked how much
  is free before a video begins. A folder that is gone is not made anew.
- **The person comes first.** While they drive, a program is told `busy`, and a video that was asked for before waits, whether it has begun or its track is still being built. If they save a video themselves, a program's is put aside and goes on after it. There is one video at a time for all programs: the second is `busy`, `why: video`.
- **The person sees it:** the line at the top (*Film maker is saving a video: 40 %*), the one at the bottom with the program's name, and the card.
- **Only .mp4.** `kind: pictures` is refused: nobody knows beforehand how much room they take. What the encoder cannot do is `unavailable`, `why: no_encoder`; on macOS and Linux that is every video for now.
- **Nobody has to look.** A track that was opened just now, or in a minimised window, is built first, and the video begins then; if another track is opened before that, the job ends (`conflict`, `why: track`). A track that is not there after two minutes ends it, too (`track_not_built`), so that nobody else is `busy` because of it for good. A test makes the same video in a minimised window and in one that is seen, byte for byte.

**What came otherwise than it was planned:** `to` has no `"return"` and no `{ "path" }` beside `app`, and `overwrite` is gone, where the plan had it ignored: what is not there needs no rule. In the code: `host/videos.rs` (the folder and the 20 GB), `films/command.rs` (`look_at`, `begin_later`), `films/mod.rs` (`Whose`, `Aside`).

## 9. Training

`tmds-py` rests on `tmds-sim`, never on this crate: a call through a pipe costs 60 microseconds, a step of the simulation less than one.
It uses the same names and units as the commands: steps with the countdown from -181, `position_m`, `kmh`, the buttons' names.
What it finds comes into the studio as ghost files: importing many of them is to be **one call and one undo step**, `ghosts.import` with a list.

## 10. The commands that came with part 1

| Command | Kind | Parameters | Result |
|---|---|---|---|
| `app.hello` | Q | `api`?, `name`? | `api`, `version`, `studio` (`own`, `joined`), `session`, `you`, `window`, `game`, `track`, `driver`, `revision`, `changes_by_others`, `rights` |
| `commands.list` | Q | `group`?, `find`? | `commands`: `method`, `changes` (`nothing`, `view`, `project`), `undo`, `words` |
| `commands.get` | Q | `method` | `params` and `options` as JSON Schema, `returns`, `example`, `dry_run`, `needs`, `strangers` |
| `jobs.wait` | Q | `job`? | `state`, and with `job` what it has made; or the job's error. Without `job`: the caller's own work |
| `jobs.get` | Q | `job` | `state`, `ghost`, `error`; of a video also `done`, `of`, `attempt`, `file`, `size`, `sound_file` |
| `jobs.cancel` | V | `job` | `job`, `state`: `failed` if it was stopped, `done` if it was done already. Of a video it answers when nothing of it is left |
| `video.get_plan` | Q | as `video.export`, without `to` | only in the app: what a video would come to ([video.md](video.md)) |
| `video.export` | J | `to`: `{ "app": NAME }`, and what of the race ([commands.md](commands.md)) | only in the app (8.7): `job`, `state`, `length_s`, `pictures`, `about_bytes`, and when it is there `file`, `size`, `sound_file` |
| `calls.cancel` | V | `id`, `batch`? | `asked_to_stop`: how many |
| `events.subscribe` | V | `events` | `events`: in place of those chosen before; an empty list ends it |
| `tracks.list` | Q | `environment`?, `with_ghosts`? | `tracks`: `track`, `name` (`Stadium A1`, as in the app), `environment`, `kind`, `has_ghosts`, `can_drive` |
| `tracks.get` | Q | `track`? | `laps`, `checkpoints`, `blocks`, `medals`, `start_m`, `open` |
| `tracks.open` | J | `track`, `balloon`? | `job`, `state` (`running` with `wait: false`), `track`, `name`, `ghosts` |
| `ghosts.get_path` | Q | `ghost`, `from_step`?, `to_step`?, `every_steps`?, `along`? | `points`: `step`, `position_m`, `distance_m`, `kmh`, `steering`, `lean_rad`, and with `along` `progress_m` |
| `tracks.look` | Q | `at`?, `centre_m`?, `radius_m`?, `size_px`? | `png` in base64, and in numbers what is where |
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
