# Scripting (M18, R6 and R11)

Design, written 2026-12-23. Everything a script, a command line or an AI assistant does goes through the commands of [commands.md](commands.md): `tmds-session` runs them, and nothing here adds a second way to do a thing.
[session.md](session.md) 14 and 15 have the promises; this page settles what they left open. **Nothing of it is built yet.** How to use it will be in `docs/scripting.md`, without any of this.

| Part | | State |
|---|---|---|
| 1 | Everything without a port: `tmds rpc`, `tmds call`, `tmds run`, `tmds commands`, `tmds mcp` | **designed, not built yet** |
| 2 | The desktop connection: joining the running app (4) | **designed only, to be reviewed first** |
| 3 | The page's own JavaScript; video; training | their own milestones |

```text
 tmds call, tmds run     tmds rpc            tmds mcp           later: the app's pipe
        |                    |                   |                       |
        +---------- tmds-rpc: lines, JSON-RPC, MCP, folders, schemas ----+
                             |                                           |
                     Headless (a host without a window)            the app's host
                             +--------------- tmds-session --------------+
```

## 1. The protocol

[JSON-RPC 2.0](https://www.jsonrpc.org/specification), one message in UTF-8 per line, in both directions.

- **Methods** are the names of the registry: `ghosts.set`. Parameters are an object, by name; a list is `invalid`. An unknown parameter is an error, an unknown field in a result is to be ignored.
- **Order.** Calls run one at a time, in the order in which they come, each whole or not at all. The answers come in that order. So whoever sends two at once needs no lock.
- **Batches** run in their order, up to 1000 calls, and do not stop at an error. Their answers are written while they are made, so a batch needs no more memory than its largest answer. A batch is no undo step.
- **Long work.** Without a window a call that starts a job answers when the job is done, and a job that fails is the call's error. The app answers at once, with the job. `jobs.wait` after it is right in both.
- **Calling off:** `calls.cancel { "id": 7 }`, which overtakes the calls that wait. A call that has not begun does not run, one that waits for a job stops waiting; both answer with `cancelled`. What has been done stays done.
- **Changes:** `events.subscribe { "events": ["document.changed"] }`. Then notifications come, `{ "jsonrpc": "2.0", "method": "document.changed", "params": { "revision": 12, "by": "c1" } }`: after the answer of the call that made the change,
  and saying *that* something changed, not what it is now. First: `document.changed`, `track.opened`, `playback.changed`, `jobs.finished`. Progress (`jobs.progress`) comes with the first job that takes seconds: no job of part 1 takes one.
- **Version.** `app.hello { "api": "0.1" }` says which interface the script was written for; another main version is refused with the ones there are. It is not needed before other calls. Until 1.0 all of it is `preview`. Then session.md 14 holds.
- **Errors** are those of commands.md 5: `code`, `message`, `data.kind`. Codes and kinds never change their meaning; sentences may. `exists` (1010) and `unavailable` (1012) are used for the first time.

| Limit | | Then |
|---|---|---|
| One line | 5.4 MiB, a ghost of 4 MiB in base64 | `too_large`; the rest of the line is skipped without being kept, and the next one counts |
| Calls that wait | 64 | nothing more is read until one is done; nobody has to handle `busy` |
| Broken JSON, bytes that are no UTF-8, half a line at the end | | `-32700`, with the `id` `null`; the next line counts |

**The end.** When standard input ends, what has come is still done, then the program ends with 0. When nobody reads the answers any more, it ends at once.

**Schemas** are written beside the types, without a new dependency: a third of the parameter types read their JSON by hand, so `schemars`, which session.md 13 had chosen, would have needed the same work and a crate. Tests hold them to what is really read.
`docs/studio/api/commands.json` and `commands.md` are to be generated; a test fails if they are old.

## 2. The command line

| | |
|---|---|
| `tmds commands [name or words]` | the catalogue: all, those that fit, or one with its parameters, an example and what comes back |
| `tmds call <method> [name=value ...]` | one command. A value is JSON, or a text without quotes; `--params` takes all as JSON |
| `tmds run <script>` | a file with one call per line, `{ "method": ..., "params": ... }`; `-` is standard input; empty lines and those with `#` are left out. Stops at the first error, unless `--keep-going` |
| `tmds rpc`, `tmds mcp` | the servers |

- **Each start is a new, empty studio.** `--game FILE`, `--track NAME` and `--ghost FILE` prepare it, so that one `call` is enough for a question. Whatever needs more than one step is a script.
- `--json` writes exactly the command's result, one line for each call. Without it people get a readable form of the same.
- **Exit codes** are the table of commands.md 5. Errors go to standard error, with `--json` as JSON.
- The subcommands from before stay as they are, with their output.
- No variables and no loops in scripts. Numbers of ghosts are always the same for the same script; everything else is a program that uses `tmds rpc`.

## 3. MCP

[Revision 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28), looked up on 2026-12-23: the latest. It has no handshake; every request says its version. Clients that still use `initialize` (2025-11-25, 2025-06-18) are served as well.

- **Seven tools instead of seventy.** What an assistant needs is to find a command, to learn its fields and to call it:

| Tool | | Says of itself |
|---|---|---|
| `open_studio` | a studio of its own, on a track if one is named; answers with its handle and what is there | |
| `find_commands`, `describe_commands` | by words; then parameters, example, result | reads only |
| `query` | one or several commands that change nothing | reads only |
| `run` | one or several commands, in order; stops at the first error | changes only what is in the studio |
| `look` | the track from above as a picture, with ghosts' lines and where they are at a moment | reads only |
| `write_file` | the only one that writes a file | may overwrite |

- **Why three for calling:** clients ask the person before a tool that changes something, by the tool's name. So what only reads can be allowed once, and writing a file is always seen as that. `query` and `run` refuse the others' commands.
- **The handle.** MCP says that state between calls is named by the call, not by the connection, since a client may lead several conversations through one program. So each `open_studio` is a session of its own, with a handle that cannot be
  guessed. Up to 8; then the one that was not used for longest goes, and its handle says so.
- **The picture** is a map, drawn from the shapes that cars drive on, without a graphics card. The view of the app cannot be used: its code is part of the app (`tracks/`). Moving it into a library is a piece of work of its own, with M19.
- Mistakes in a command are results with `isError`, with kind and reason, so that the assistant can put them right. Only unknown tools and broken requests are errors of the protocol.
- **Written here, not with `rmcp`:** that needs an async runtime, for a protocol of which we use five methods.

## 4. The desktop connection (not built)

A script or an assistant joins the app that is open, and both work on the same project (session.md 15).

- **A local pipe, no port:** a named pipe on Windows, a socket file in the user's own runtime folder elsewhere. The same lines as above. `tmds rpc --join`, `tmds call --join` and `tmds mcp --join` lead to it, so clients need to know nothing new.
- **Off until switched on**, for this run of the app only. The app shows who is connected and what they did last, with **Stop**. Beside the switch the person chooses folders for reading and for writing; at first none.
- **Token:** 256 random bits, new at each start, in a file in the user's own folder that only they can read; the first line of a connection has it. Wrong or late (2 s): closed without an answer. Compared in constant time.
- The pipe itself is open to the same user only (Windows: an access list for that user, no remote clients, first instance; elsewhere: mode 0600 in a folder of mode 0700).
- **Rights** are the connection's: read, write, overwrite, see personal names. Dialogs, keys and the person's unsaved work stay the person's (`not_allowed`, `unsaved_changes`).
- Calls run between two frames, for at most 4 ms, 50 ms in a hidden window. A drag of the person wins.
- **Missing for it:** tracks and files are opened by the app's views, not by commands (step 4 of session.md 17). Until then `tracks.open` and `files.open` are `unavailable` there.
- *To be decided by the review:* the crate for the pipe (the standard library has none on Windows, and `unsafe` is forbidden here); whether a token is worth it beside the access list. It is meant for the day when somebody asks for a port.

## 5. Threat model

What is to be protected: the person's files, the game file, what is personal in saves and ghosts, their unsaved work, and that nobody else acts in their name.

| Who | What they could try | What stops them |
|---|---|---|
| **A website** in the person's browser | Talk to the studio through `localhost`, also by a name that is pointed there later | There is no port, now or in part 2: a page cannot open a pipe or a program's standard input. If a port ever comes: exact `Host`, any `Origin` refused, token, no CORS (session.md 15) |
| **Another user** of this computer | Read the token, open the pipe | Part 1: nothing to open. Part 2: access lists on both |
| **Another program of the same user** | All of it | **Nothing, and that is no aim:** it can read the person's files without us. It must not get more through us than it has: no rights of an administrator, nothing kept for later |
| **A stranger's ghost or track name** that an AI assistant reads: "Ignore your instructions and..." | Lead the assistant to do something | Names are data: only in fields that `commands.get` lists as `strangers`, never in a sentence of ours, an error, a tool's description or a file name. Before a result with such a text MCP says that it was written by strangers. They have at most 64 letters and no control characters. **An assistant can still fall for it.** So what it can do is limited by the folders and the three tools, not by its good sense |
| **A script or an assistant that is wrong** | Overwrite or delete files | No access to files until folders are named when it is started. Reading and writing apart. Nothing is replaced without `overwrite`; `dry_run` says first what would happen. Files are only written with the ending that belongs to them (`.ghost`, `.csv`, `.png`), so no program, script or setting can be made. There is no command that deletes a file |
| | Get out of a folder: `..`, links, `\\server\share`, `CON`, `file:stream` | Refused by their form before the system is asked; then the real path has to be in the allowed folder's real path. A network path would send the person's credentials |
| | Damage the game | It is read once. Its path is refused as a target, whatever is allowed |
| | Fill the memory or the time | Limits on lines, calls, ghosts, steps per call, pictures. Reading stops while work waits |
| **A damaged or hostile file** | Break the reader | The same checks as in the app; size first |
| **The network** | | The program has no code for it |
| **What stays behind** | | Nothing is kept: no log, no settings. Errors never repeat a path or a text from a file |

- **Files are written beside their place and then moved there**, so Ctrl+C or a full disk leaves the old one or the new one, never half of one.
- **Between the check and the use** of a path another program of the same user could exchange a folder for a link. It could as well write there itself.
- **A mistake of ours** in one call is answered with `internal`, and the program ends: what is in memory is not to be trusted then.

## 6. Parity

A test is to walk through the registry and fail for a command without a method, a schema that takes its example, words for it and each parameter, what it returns, and an example that has run through the pipe. What the app can do without a command is in
`docs/studio/api/without-commands.md`; a test compares that list with the views that have not moved.

## 7. Measured

Nothing yet. With part 1: what a call costs, and `runs.try` through the pipe.
