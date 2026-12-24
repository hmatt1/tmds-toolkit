Drive on the tracks in your own copy of TrackMania DS, edit your drives, and look at everything that is in the game. You need your own copy of **TrackMania DS (USA)**; there is no game in this download.

**The quickest way needs no download at all: [the toolkit in your browser](https://hmatt1.github.io/tmds-toolkit/).**

| Your computer | Download |
|---|---|
| Windows 10 or 11 | `tmds-toolkit-{VERSION}-windows-x64.zip` |
| Linux, 64-bit | `tmds-toolkit-{VERSION}-linux-x86_64.tar.gz` (without sound and gamepads so far) |
| Mac | none yet: Apple wants a paid signature. The version in the browser runs there |

**To start it:** unpack all of it (on Windows right-click, *Extract All…*), open the folder, and double-click **TMDS toolkit**. Nothing is installed, and `READ ME.txt` says more.

### "Windows protected your PC"

Windows says that of every program that few people have downloaded and that has no paid signature. This one has none. It does not mean that something was found. Click **More info**, then **Run anyway**.

If there is no *Run anyway*, or Windows says that *Smart App Control* has blocked it, your computer only starts signed programs. Please don't switch that protection off for us, and use the version in the browser.

### Is this really it?

Only download it from this page. Whoever wants to be sure:

- **The checksum** in `SHA256SUMS.txt` shows that the download has arrived whole. In a terminal: `certutil -hashfile FILE SHA256` on Windows, `sha256sum FILE` on Linux.
- **Where it was made:** GitHub's own computers have built these files from the source at commit {COMMIT}, and GitHub vouches for that. With [GitHub's tool](https://cli.github.com/): `gh attestation verify FILE -R hmatt1/tmds-toolkit`

### New versions

The toolkit never asks a server for anything, so it does not tell you of new ones. A new version finds what the old one has kept.
