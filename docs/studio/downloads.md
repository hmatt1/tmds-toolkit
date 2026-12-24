# Ready-made downloads

For people who don't build programs. **State: prepared, and nothing is published.** Whether and when is for the owner to decide ([below](#what-the-owner-decides)). The Windows archive was built and tried on one
computer; the Linux one and the workflow have never run.

The website stays the first thing that anybody is sent to: it needs no download and is always the newest. A download is for whoever wants videos as `.mp4` with Windows' encoder, files on the disk rather than in a browser, or `tmds`.

## What there is

| | Windows (x64) | Linux (x86_64) | Mac |
|---|---|---|---|
| File | `tmds-toolkit-0.1.0-windows-x64.zip`, 13.4 MB (35 MB unpacked) | `tmds-toolkit-0.1.0-linux-x86_64.tar.gz` | none |
| Start | unpack, double-click **TMDS toolkit** | unpack, double-click `tmds-toolkit` | |
| Needs | Windows 10 or 11, a graphics card with Vulkan, DirectX 12 or OpenGL. No Visual C++ files: they are built in | glibc 2.28 (2018) or newer, Vulkan or OpenGL, X11 or Wayland; xdg-desktop-portal for choosing files | |
| Missing | | sound, gamepads, `.mp4` (as in every Linux build, [app.md](../app.md)) | |

Inside: the app, `tmds`, `READ ME.txt`, `Licences/`, and on Windows `Command line.cmd`.

- **An archive and no installer.** An installer has to be a program as well, so Windows would warn of it in the same way; it would want a tool more to build, and leave things in the system. Here nothing is installed, and whoever deletes the folder is rid of it. What an installer has and this has not: an entry in
  the Start menu, and opening a file by a double click. That can come later.
- **No AppImage.** Our program already carries everything that a system may lack, and loads the rest when it runs. An AppImage would add a tool, and needs FUSE on some systems.
- **Linux is built on AlmaLinux 8,** in a container: programs run on systems that are as old as the one they were built on, or newer. GitHub's own oldest image is newer, and [ends in April 2027](https://github.com/actions/runner-images/issues/14254); AlmaLinux 8 is looked after [until 2029](https://wiki.almalinux.org/release-notes/).
- **No Mac.** A Mac refuses programs that Apple does not know. That takes a paid developer account (99 dollars a year) and somebody with a Mac to try it. The version in the browser runs there.
- **`tmds` for somebody who has never seen a terminal,** in three sentences, as in `READ ME.txt`: *"tmds" is the toolkit without a window: you type a line, and it lists, checks or extracts something, or drives. Double-click "Command line" in this folder: a black window opens and shows what it can do. It never changes your game or your saves, and you never
  need it for driving.* If `tmds` makes a patched **copy** of somebody's game one day, the last sentence stays true, and a line like the example in that window can say how.

## "Windows protected your PC"

The programs are not signed. What a person meets, and what `READ ME.txt` and the download page say about it:

1. **SmartScreen:** a blue window, for every program that few people have downloaded and that has no signature. *More info*, *Run anyway*. It knows files by their content, so each new version begins at nothing. Edge may also say while downloading that the file is not commonly downloaded: *Keep*.
2. **Smart App Control,** on some computers with Windows 11: there it does not start at all. Microsoft: ["There is currently no way to bypass Smart App Control protection for individual apps."](https://support.microsoft.com/en-us/windows/smart-app-control-frequently-asked-questions-285ea03d-fa88-4d56-882e-6698afdb7003) We ask nobody to switch it off, and send them to the browser.

**A signature would end the second and, in time, the first.** [SignPath Foundation](https://signpath.org/terms.html) signs open source for free, in its own name: it wants an OSI licence for all parts (we have that), a build from the public source (this one is), two-factor login for everybody in the team, a page about it, and "a certain verifiable
reputation" for programs that people start. So it may say no to a young project. Bought certificates cost money every year and carry the owner's name.

## Whether a file is the real one

- **`SHA256SUMS.txt`** beside the downloads. It shows that a file has arrived whole, not where it comes from: whoever could change the one could change the other.
- **Artifact attestations:** GitHub signs that a file with this content was made by this workflow from this commit. [Free for public repositories](https://github.com/marketplace/actions/attest-build-provenance). To check: `gh attestation verify FILE -R hmatt1/tmds-toolkit`, with GitHub's own tool, so only few will. **The signature goes into
  [a public log that nobody can delete from](https://docs.github.com/en/actions/concepts/security/artifact-attestations)**: the names and hashes of the files, the repository and the commit. That happens when the workflow runs, before anything is published.
- **Immutable releases** (a setting of the repository): once published, neither the files nor the tag can be changed. Recommended, and to be switched on by the owner. It fits, as the files are all in the draft before.

## The workflow

`.github/workflows/downloads.yml`. **Only by hand** (*Actions*, *Downloads*, *Run workflow*), and it asks for the version. It ends with a **draft** of a release: only those who may write to the repository see it. A person reads it, tries the files, and presses *Publish*, or deletes it.

1. The version is the one in `Cargo.toml`, and there is no release of it.
2. The same tests as for every push (`ci.yml`, called from here).
3. Windows and Linux: `tools/downloads/pack.py`, the same script as on anybody's computer.
4. Checksums, the attestation, the draft, with the text from `tools/downloads/notes.md`.

Only the last job may write, and it runs nothing that was built. There are no caches, and the only actions are GitHub's own.

**GitHub shows *Run workflow* only for workflows that are on `main`.** So it has to be there before it can be tried, also for another branch. That publishes nothing. The first run is the first time that the Linux part is tried at all: expect to mend something.

`pack.py` stops if

- a program has a path of the computer in it (`--remap-path-prefix` replaces them: a message says `packages\egui-0.38.1\src\...`);
- the Windows programs need a file that not every Windows has, or the Linux ones a newer glibc or another library;
- a package has a licence that nobody has looked at, or brings a font that nobody has looked at;
- the programs from the finished archive, unpacked elsewhere, don't say their version.

**Size and time,** on a desktop with 4 jobs:

| | App | `tmds` | Archive | Build |
|---|---|---|---|---|
| as it is (`strip`) | 26.5 MB | 8.2 MB | 13.4 MB | 5.4 min |
| with LTO (`fat`, one unit) | 24.2 MB | 7.9 MB | 13.0 MB | 7.4 min |

So there is no LTO: 3 % is not worth another program than the one that is tested with `--release`. Two files make most of the rest: Rust's own licences (1.5 MB) and those of the libraries (0.4 MB), 0.2 MB packed.

## Licences

198 packages are in the Windows programs and 284 in the Linux ones. All allow it, and nearly all want their text to come along (`MIT`: "The above copyright notice and this permission notice shall be included in all copies"). `pack.py` collects them itself, out of the packages, into `Licences/Libraries and fonts.txt`: each text once, 115 of them.

**Why no ready tool.** [cargo-about](https://github.com/EmbarkStudios/cargo-about) (MIT or Apache-2.0) is the usual one and good. But it goes by what a package says of itself, and the fonts show where that ends: `sctk-adwaita` (Linux) says MIT and brings the font *Cantarell*, which is under the OFL. `epaint_default_fonts` has the texts of Ubuntu, Hack, Noto Emoji
and two icon fonts in files with names of their own. And 16 packages, among them all of egui, have forgotten their text; as each of them allows Apache-2.0 or the Boost licence, which name nobody, that text stands there for them.

Looked at in `Cargo.lock` as a whole: nothing in the programs is under the GPL or LGPL alone. `tmds-oracle`, which is only for tests, can use Unicorn (GPL); it is not in the downloads. `Rust.html` is what the Rust project itself says about its library.

**The website has the same duty,** and has no such page yet. To be done with this or soon after.

## Version numbers

`0.0.0` today. **Proposed:** `0.1.0` for the first download. After that the middle number goes up with every new download, the last one if it only mends the one before. `1.0.0` when the owner says so. It promises nothing about commands or files; what those keep is said in their own documents.

It stands in one place, `Cargo.toml`, and is changed in a commit of its own (with `Cargo.lock`, which `cargo check` writes). The workflow takes no other. Between two downloads the number stays, and the commit tells them apart.

**Where it is seen:** `Version 0.1.0 (1a2b3c4)`, small, at the end of the page *Library* and of the start page; `tmds --version`; `READ ME.txt`; under *Properties* of the `.exe`. The commit comes from `TMDS_COMMIT` while it is built. Without that it says *own build*. The website says the same, with the last commit that has changed something of the site: a commit that only changes a text is no new version of it.

## Updates

**None by itself, and nothing asks a server.** The toolkit says so on the page *Library*, and `READ ME.txt` and the download page say so, too. A new version is another folder, and finds the library of the old one. ([library.md](library.md) 6 is about older versions and a newer library.)

## The app itself

- **Its icon** is the website's: the road with a bend, drawn by `tools/site/icons.py`, in `icon.ico` in seven sizes, each drawn for itself. `build.rs` puts it into the `.exe` with [winresource](https://crates.io/crates/winresource) (MIT, only while building). The window has it, too.
- **No black window:** the feature `no-console`, only in the downloads. Whoever starts the app with `cargo run` still reads in the terminal what it says.
- **If it cannot start,** or stops because of a mistake, there is no terminal to read it in. So a small window of Windows' says why, with the version. Not with `--film`, where nobody sits in front.
- `--version` and `--help` answer without a window, a library or a graphics card.

## What the owner decides

1. **Whether there are downloads at all,** and when. Everything can wait: the files do nothing until somebody runs the workflow.
2. **The numbers:** is `0.1.0` right, and the rule above?
3. **The public log:** is it fine that the first run leaves a line there that nobody can delete, also if the draft is thrown away? If not, the step "Vouch for them" has to go for the first try.
4. **A signature:** ask SignPath Foundation, now or after the first downloads? Until then some computers with Windows 11 cannot start it at all.
5. **Immutable releases** in the settings of the repository: yes is recommended.
6. **Linux without sound:** publish it like that, wait, or only Windows at first? (Sound needs ALSA's files while building. In a container of our own that is easy; the ordinary build and CI would stay as they are.)

## Text for the README

For when there is something to download. It goes to the beginning of *Run it on your computer*, and what stands there now follows under *Build it yourself*.

> **[Download the toolkit](https://github.com/hmatt1/tmds-toolkit/releases/latest)** for Windows or Linux. Unpack it, open the folder, and double-click **TMDS toolkit**. Nothing is installed, and you need your own copy of the game.
>
> Windows says "Windows protected your PC", as of every program without a paid signature: click **More info**, then **Run anyway**. If your computer doesn't offer that, use the [version in your browser](https://hmatt1.github.io/tmds-toolkit/), which can do nearly everything.
>
> The toolkit doesn't look for new versions by itself. For a Mac there is no download yet.
