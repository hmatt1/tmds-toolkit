Drive on the tracks in your own copy of TrackMania DS, edit your drives, and look at everything that is in the game. You need your own copy of **TrackMania DS (USA)**; there is no game in this download.

**The quickest way needs no download at all: [the toolkit in your browser](https://hmatt1.github.io/tmds-toolkit/).** It also runs on Linux and on a Mac, for which there is no download of the app yet.

**For Windows 10 or 11:** `tmds-toolkit-{VERSION}-windows-x64.zip`. Right-click it, *Extract All…*, open the folder, and double-click **TMDS toolkit**. Nothing is installed, and `READ ME.txt` says more.

**To teach a computer to drive, with Python 3.11 or newer:** `tmds_py-{VERSION}-….whl`, the one with `win_amd64` for Windows, the one with `manylinux` for Linux. Don't open it: [three steps](https://github.com/hmatt1/tmds-toolkit/blob/main/docs/training.md) say what to do with it.

### "Windows protected your PC"

**Only go on if you have downloaded it from this page.** Windows says this of every program that few people have downloaded and that has no paid signature. This one has none. Click **More info**, then **Run anyway**.

- **If Windows says that it has *found* something,** a virus or a threat with a name, don't start it, and please [tell us](https://github.com/hmatt1/tmds-toolkit/issues).
- If there is no *Run anyway*, or Windows says that *Smart App Control* has blocked it, your computer only starts signed programs. Please don't switch that protection off for us, and use the version in the browser.

### Is this really it?

- **The checksum** in `SHA256SUMS.txt` shows that the download has arrived whole. In a terminal: `certutil -hashfile FILE SHA256`
<!-- vouched -->
- **Where it was made:** GitHub's own computers have built these files from the source at commit {COMMIT}, and GitHub vouches for that. With [GitHub's tool](https://cli.github.com/): `gh attestation verify FILE -R hmatt1/tmds-toolkit --signer-workflow hmatt1/tmds-toolkit/.github/workflows/downloads.yml`
<!-- end -->

### New versions

The toolkit never asks a server for anything, so it does not tell you of new ones. A new version finds what the old one has kept.

This is an unofficial fan project, free, and under the MIT licence. It is not affiliated with or endorsed by those who made the game.
