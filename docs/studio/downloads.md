# Ready-made downloads

For people who don't build programs. **State: decided for 1.0.0, Windows only and unsigned; nothing is published yet.** What is still for the owner is [below](#what-the-owner-decides). The Windows archive was built and tried on one
computer, and the Python package on GitHub; the app for Linux and the workflow *Downloads* have never run. **Windows comes first:** Linux is only built for practice, and nothing of it is kept, until [one licence](#linux-and-one-licence) is settled.

The website stays the first thing that anybody is sent to: it needs no download and is always the newest. A download is for whoever wants videos as `.mp4` with Windows' encoder, files on the disk rather than in a browser, or `tmds`.

## What there is

| | Windows (x64) | Linux (x86_64) | Mac |
|---|---|---|---|
| File | `tmds-toolkit-1.0.0-windows-x64.zip`, 19.4 MB (53 MB unpacked) | `tmds-toolkit-1.0.0-linux-x86_64.tar.gz`, not published | none |
| Start | unpack, double-click **TMDS toolkit** | unpack, double-click `tmds-toolkit` | |
| Needs | Windows 10 or 11, a graphics card with Vulkan, DirectX 12 or OpenGL. No Visual C++ files: they are built in | glibc 2.28 (2018) or newer, Vulkan or OpenGL, X11 or Wayland; xdg-desktop-portal for choosing files | |
| Missing | | a licence to be settled; sound, gamepads, `.mp4` (as in every Linux build, [app.md](../app.md)) | |

Inside: the app, `tmds`, `READ ME.txt`, `Licences/`, and on Windows `Command line.cmd`.

- **An archive and no installer.** An installer has to be a program as well, so Windows would warn of it in the same way; it would want a tool more to build, and leave things in the system. Here nothing is installed, and whoever deletes the folder is rid of it. What an installer has and this has not: an entry in
  the Start menu, and opening a file by a double click. That can come later.
- **No AppImage.** Our program already carries everything that a system may lack, and loads the rest when it runs. An AppImage would add a tool, and needs FUSE on some systems.
- **Linux is built on AlmaLinux 8,** in a container: programs run on systems that are as old as the one they were built on, or newer. GitHub's own oldest image is newer, and [ends in April 2027](https://github.com/actions/runner-images/issues/14254); AlmaLinux 8 is looked after [until 2029](https://wiki.almalinux.org/release-notes/).
- **No Mac.** A Mac refuses programs that Apple does not know. That takes a paid developer account (99 dollars a year) and somebody with a Mac to try it. The version in the browser runs there.
- **`tmds` for somebody who has never seen a terminal,** in three sentences, as in `READ ME.txt`: *"tmds" is the toolkit without a window: you type a line, and it lists, checks or extracts something, or drives. Double-click "Command line" in this folder: a black window opens and shows what it can do. It never changes your game or your saves, and you never
  need it for driving.* It can't, even if somebody mixes two files up: `never_over` ([scripting.md](scripting.md)). If `tmds` makes a patched **copy** of somebody's game one day, the last sentence stays true, and a line like the example in that window can say how.

## "Windows protected your PC"

The programs are not signed. What a person meets, and what `READ ME.txt` and the download page say about it:

1. **SmartScreen:** a blue window, for every program that few people have downloaded and that has no signature. *More info*, *Run anyway*. It knows files by their content, so each new version begins at nothing. Edge may also say while downloading that the file is not commonly downloaded: *Keep*.
2. **Smart App Control,** on some computers with Windows 11: there it does not start at all. Microsoft: ["There is currently no way to bypass Smart App Control protection for individual apps."](https://support.microsoft.com/en-us/windows/smart-app-control-frequently-asked-questions-285ea03d-fa88-4d56-882e-6698afdb7003) We ask nobody to switch it off, and send them to the browser.

**A signature would end the second and, in time, the first.** [SignPath Foundation](https://signpath.org/terms.html) signs open source for free, in its own name: it wants an OSI licence for all parts (we have that), a build from the public source (this one is), two-factor login for everybody in the team, a page about it, and "a certain verifiable
reputation" for programs that people start. So it may say no to a young project. Bought certificates cost money every year and carry the owner's name.

## Whether a file is the real one

- **`SHA256SUMS.txt`** beside the downloads. It shows that a file has arrived whole, not where it comes from: whoever could change the one could change the other.
- **Artifact attestations:** GitHub signs that a file with this content was made by this workflow from this commit. [Free for public repositories](https://github.com/marketplace/actions/attest-build-provenance). To check, with GitHub's own tool, so only few will:
  `gh attestation verify FILE -R hmatt1/tmds-toolkit --signer-workflow hmatt1/tmds-toolkit/.github/workflows/downloads.yml`. Without the last part any workflow of the repository would do. **The signature goes into
  [a public log that nobody can delete from](https://docs.github.com/en/actions/concepts/security/artifact-attestations)**: the name and hash of the file, the repository and the commit. So it is a switch of its own, off at first, works only on `main`, and is the very last step: after the draft has been tried.
- **Immutable releases** (a setting of the repository): once published, neither the files nor the tag can be changed. Recommended, and to be switched on by the owner. It fits, as the files are all in the draft before.

## The workflow

`.github/workflows/downloads.yml`. **Only by hand** (*Actions*, *Downloads*, *Run workflow*), and it asks for the version. It ends with a **draft** of a release: only those who may write to the repository see it. A person reads it, tries the file, and presses *Publish*, or deletes it.

1. The version is the one in `Cargo.toml`, and there is no release of it. No answer is not "there is none".
2. The same tests as for every push (`ci.yml` and `python.yml`, called from here).
3. Windows: `tools/downloads/pack.py`, the same script as on anybody's computer. The Python package for Windows and Linux: `tools/wheel.py`. The app for Linux: the same with `--practice`, which keeps nothing. Nothing waits for that one.
4. **The owner is asked.** Then the draft, with the checksum and the text from `tools/downloads/notes.md`. It stops if there is a draft of this version already.
5. Only if somebody has asked for it: **the owner is asked again,** when the draft has been tried, and then GitHub vouches for the file.

**Before the first run,** in *Settings*, *Environments*: one called `downloads`, with the owner as *required reviewer*, and *Prevent self-review* off: whoever starts the run could not approve it otherwise. The workflow looks whether it is there and stops if not, as GitHub would make one that asks nobody.

**What one job can do to another.** All jobs of a run share the place where files are passed on, so one that has been tampered with could swap the archive. Therefore each job that builds says the SHA-256 of its files itself, and the two that follow compare. Those two run nothing that was built, and each has only the right that it needs. The actions in this workflow are
GitHub's own, named by their commits, as a tag can be moved. The tests use two by others (`Swatinem/rust-cache`, `taiki-e/install-action`); they have no rights, and what is built for the download uses neither them nor any cache.

**GitHub shows *Run workflow* only for workflows that are on `main`.** So it has to be there before it can be tried, also for another branch. That publishes nothing. The first run is the first time that the Linux part is tried at all: expect to mend something.

`pack.py` stops if

- a program has a path of the computer in it (`--remap-path-prefix` replaces them: a message says `packages\egui-0.38.1\src\...`);
- the Windows programs need a file that not every Windows has, or the Linux ones a newer glibc or another library;
- a package has a licence that nobody has read, brings a font that nobody has looked at, has no text of the licence that was chosen, or brings one that it does not name;
- the programs from the finished archive, unpacked elsewhere, don't say their version.

**Size and time,** on a desktop with 4 jobs, on 2026-12-24. **On 2026-12-25, with the block editor, own tracks into the game and trainings merged:** the app 36.1 MB, `tmds` 14.8 MB, the archive 19.4 MB; built in 9 min with 8 jobs beside other work, and in 3.6 min with nothing beside it. Everything that `pack.py` looks for was in order.

| | App | `tmds` | Archive | Build |
|---|---|---|---|---|
| as it is (`strip`) | 26.5 MB | 8.2 MB | 13.4 MB | 5.4 min |
| with LTO (`fat`, one unit), measured before | 24.2 instead of 26.5 MB | 7.9 instead of 8.2 MB | 13.0 instead of 13.4 MB | 7.4 min |

So there is no LTO: 3 % is not worth another program than the one that is tested with `--release`. Most of the rest are Rust's own licences (1.5 MB).

## Before *Publish* is pressed

The run ends with a draft, under *Releases*, that only the owners see. **The run may be red and the draft still good:** nobody waits for the job `linux`, which is for practice. All others have to be green.

1. **The draft:** its title and tag have the right version, and *Target* is the commit that you meant.
2. **Four files and no other:** `tmds-toolkit-VERSION-windows-x64.zip` (about 19 MB), two `tmds_py-VERSION-….whl` (`win_amd64` and `manylinux`, about 1 MB each), `SHA256SUMS.txt`. GitHub adds the source by itself when it is published.
3. **The sums:** download all four with the browser into an empty folder, and in PowerShell there:
   `Get-Content SHA256SUMS.txt | % { $h, $n = $_ -split ' [ *]', 2; "$((Get-FileHash $n).Hash -eq $h)  $n" }`. Three times `True`.
4. **The app, as a stranger would:** *Extract All…*, double-click **TMDS toolkit**, *More info*, *Run anyway*. The start page says `Version VERSION (commit)`, with the commit of the draft and **without the word "changed"**. Your own library is there. Drive a moment, with sound, close it, and start it again.
5. **`READ ME.txt`** begins with the same version, and what it says about starting is what you have just seen. **Command line** opens and lists what `tmds` can do.
6. **The Python package:** the [three steps](../training.md) with the `win_amd64` file, until the car drives.
7. **The text of the draft:** no `{` and no `<!--` is left in it. Click every link once. "GitHub vouches for that" stands there only if you have ticked *vouch*; then approve that last step first, or take the sentence out.
8. *Set as the latest release* is ticked. If releases are to be immutable, that setting is on before: afterwards neither files nor tag can be changed.

**After it:** open the page of the releases in a private window, where you are nobody, and download the archive once more. The tag `vVERSION` is on the commit of the draft. If something is wrong before *Publish*: delete the draft, mend it, and run the workflow again; the number can stay.

## Licences

183 libraries are in the Windows programs. All allow it, and nearly all want their text to come along (`MIT`: "The above copyright notice and this permission notice shall be included in all copies"). `tools/licences.py` collects them, out of the packages themselves, for the archive (`Licences/Libraries and fonts.txt`) and for the website
([app.md](../app.md), "Licences"). Where a package leaves the choice, one licence is chosen and named, its text has to be there, and those of the others are left out.

**Why no ready tool.** [cargo-about](https://github.com/EmbarkStudios/cargo-about) (MIT or Apache-2.0) is the usual one and good. But it goes by what a package says of itself, and the fonts show where that ends: `sctk-adwaita` (Linux) says MIT and brings the font *Cantarell*, which is under the OFL. `epaint_default_fonts` has the texts of Ubuntu, Hack, Noto Emoji
and two icon fonts in files with names of their own. And some packages, among them all of egui, have forgotten their text; as each of them allows Apache-2.0 or the Boost licence, which name nobody, that text stands there for them.

`tmds-oracle`, which is only for tests, can use Unicorn (GPL); it is in no download. `Rust.html` is what the Rust project itself says about its library.

### Linux, and one licence

`wayland-protocols-plasma` 0.3.12 says MIT, and its own few lines are. But it is made of KDE's descriptions of protocols, and most of those are under **LGPL-2.1-or-later**. `winit`, which opens our window, uses one of them: `blur.xml`, 30 lines that name two objects and five requests. From these a program makes code while it is compiled, and **that
code is in our Linux program.** (winit asks KDE with it to blur what is behind a window. We never do.) Neither the website nor the Windows programs have any of it.

We are no lawyers. The ways, as we see them:

1. **Do what the LGPL asks.** Its text and a note come along; and whoever has the program must be able to change that part and build it anew. They can: all of the source is public, with the commit in the program and the script that builds it. *This is what we would do.*
2. **Leave Wayland out** for Linux (`eframe` without `wayland`, no `winit` features for it). The window then goes through XWayland, which nearly every Wayland desktop has; text can be less sharp on screens with a scale such as 125 %. The question is gone, and so is `sctk-adwaita` with its font.
3. **Ask the makers** of `winit` or `wayland-rs` to make that part optional. The best for everybody, and it can take long.

## The Python package

`tools/wheel.py` builds `tmds_py-1.0.0-cp311-abi3-….whl` for Windows and Linux, 1.2 MB each, with the same care: no path of a computer, no library that is not everywhere, everybody's licences in it. One file does for every Python from 3.11 on. The workflow *Python* builds both and keeps them for 14 days, for people with an account at GitHub.
**They are in the draft of a release** beside the Windows archive, so a beginner needs neither Git nor Rust ([training.md](../training.md)). None of the libraries in them has an open question like the one above.

**maturin builds them,** the only program from elsewhere that touches what is handed out: `tools/wheel.txt` has the checksums of the two files that may be used, so nobody can swap it. For another version, look it up and change both. The job that builds a wheel does not try it, as that would run numpy and others beside the finished file; `python.yml` tries the same wheel, and has to be through before.

## Version numbers

**`1.0.0`, decided by the owner on 2026-12-25,** for the first download. After that the middle number goes up with every new download, the last one if it only mends the one before. What is new for people stands in [CHANGELOG.md](../../CHANGELOG.md). The number says nothing about commands: what those keep is in [scripting.md](scripting.md). **About what is kept on somebody's disk there is a promise,** from the first download on: that version stays out there for ever, and shares the library with every later one. What later ones have to keep to is in
[library.md](library.md) 7.4, "What every later version has to keep to".

It stands in one place, `Cargo.toml`, and is changed in a commit of its own (with `Cargo.lock`, which `cargo check` writes). The workflow takes no other. Between two downloads the number stays, and the commit tells them apart.

**Where it is seen:** `Version 1.0.0 (1a2b3c4)`, small, at the end of the page *Library* and of the start page; `tmds --version`; `READ ME.txt`; under *Properties* of the `.exe`. The commit comes from `TMDS_COMMIT` while it is built. Without that it says *own build*.

**The website says another word in brackets:** the first letters of the version that `worker.py` makes out of the contents of all files. Were the commit in the program, every commit, also one that only changes a test, would be a new version of the site: 4 MB for everybody, and "A new version is ready" for nothing. `version.txt` beside the page has the version and
the commit of what is there now; the log of the workflow *Pages* has them for older ones.

## Updates

**None by itself, and nothing asks a server.** The toolkit says so on the page *Library*, and `READ ME.txt` and the download page say so, too. A new version is another folder, and finds the library of the old one. Both share it, and `READ ME.txt` says so: an older one leaves a library alone that has become too new for it.

## The app itself

- **Its icon** is the website's: the road with a bend, drawn by `tools/site/icons.py`, in `icon.ico` in seven sizes, each drawn for itself. `build.rs` puts it into the `.exe` with [winresource](https://crates.io/crates/winresource) (MIT, only while building). The window has it, too.
- **No black window:** the feature `no-console`, only in the downloads. Whoever starts the app with `cargo run` still reads in the terminal what it says.
- **If it cannot start,** or stops because of a mistake, there is no terminal to read it in. So a small window of Windows' says why, with the version. Not with `--film`, where nobody sits in front.
- `--version` and `--help` answer without a window, a library or a graphics card.

## What the owner decides

1. **Whether there are downloads at all. Decided:** yes, for Windows, with 1.0.0.
2. **The numbers. Decided:** 1.0.0.
3. **The environment** `downloads` in the settings, with themselves as reviewer. Nothing runs before that.
4. **The public log:** vouch for the first real download? A trial never does.
5. **A signature. Decided:** 1.0.0 has none. Asking SignPath Foundation is in the [backlog](../backlog.md). Until then some computers with Windows 11 cannot start it at all.
6. **Immutable releases** in the settings of the repository: yes is recommended.
7. **Linux. Decided:** not with 1.0.0. Later: [which way with that licence](#linux-and-one-licence)? And publish it without sound, or wait? (Sound needs ALSA's files while building. In a container of our own that is easy; the ordinary build and CI would stay as they are.)
