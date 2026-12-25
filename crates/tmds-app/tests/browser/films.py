"""A visitor saves a race as a video in the real browsers of this computer, and `ffmpeg` compares it with the same film from the desktop app.

    cd crates/tmds-app
    trunk build --release --locked --features browser-tests --dist ../../target/browser-tests --public-url /store/
    cd ../..
    TMDS_ROM=path/to/rom.nds TMDS_RENDER_DIR=out cargo test -p tmds-app --release write_the_browsers_film -- --ignored
    python crates/tmds-app/tests/browser/films.py target/browser-tests --rom path/to/rom.nds --native out/native.mp4

Without windows, muted, with throwaway profiles, from 127.0.0.1 (`run.py`; the visitor's way is `film` in `walk.js`). Every picture has to be the one
with that number of the other film, and not the one before or after it; the sound has to fit to the sample. Each browser does it twice, the second time
as if it had no AAC, like Firefox: then the sound comes as a WAV file. `--keep` keeps the films in a folder.
Needs `ffmpeg`, `ffprobe` and numpy. Nothing leaves this computer.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

import numpy as np

sys.dont_write_bytecode = True
import run as app  # noqa: E402

# So that this can run beside the other tests.
PORT = 8821
SIZE = (320, 180)
RATE = 48000


def probe(film):
    about = ["ffprobe", "-v", "error", "-show_entries", "stream=codec_name,width,height,nb_frames,color_transfer", "-of", "json", film]
    return json.loads(subprocess.run(about, capture_output=True, check=True).stdout)["streams"]


def pictures(film):
    scale = f"scale={SIZE[0]}:{SIZE[1]}:flags=area,format=rgb24"
    command = ["ffmpeg", "-v", "error", "-nostdin", "-i", film, "-vf", scale, "-fps_mode", "passthrough", "-f", "rawvideo", "-"]
    raw = subprocess.run(command, capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.uint8).reshape(-1, SIZE[1], SIZE[0], 3).astype(np.float32)


def sound(film):
    command = ["ffmpeg", "-v", "error", "-nostdin", "-i", film, "-map", "0:a", "-f", "f32le", "-ac", "2", "-"]
    raw = subprocess.run(command, capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.float32).reshape(-1, 2)


def compare(film, wav, native):
    """What is wrong, and what there is to say."""
    ours, theirs = pictures(film), pictures(native)
    if ours.shape != theirs.shape:
        return f"{len(ours)} pictures, and {len(theirs)} in the other film", ""
    off = lambda a, b: np.abs(a - b).mean(axis=(1, 2, 3))
    same = off(ours, theirs)
    wrong = []
    told_apart = 0
    for by in (-1, 1):
        n = np.arange(1, len(ours) - 1)
        moves = off(theirs[n], theirs[n + by]) > 1.0
        told_apart += int(moves.sum())
        nearer = off(ours[n], theirs[n + by]) <= same[n]
        wrong += [int(i) for i in n[moves & nearer]]
    if wrong:
        return f"these pictures look like the one beside them: {wrong[:20]}", ""
    if same.max() > 8:
        return f"picture {int(same.argmax())} is off by {same.max():.1f} of 255", ""
    a, b = sound(wav or film), sound(native)
    n = min(len(a), len(b))
    if abs(len(a) - len(b)) > 2048 or n < RATE:
        return f"{len(a)} samples of sound, and {len(b)} in the other film", ""
    # A second from the beginning, the middle and near the end.
    for at in (2000, n // 2, n - RATE - 2000):
        piece = b[at : at + RATE, 0]
        fits = [float(np.dot(a[at + s : at + s + RATE, 0], piece)) for s in range(-40, 41)]
        best = int(np.argmax(fits)) - 40
        if best:
            return f"the sound at sample {at} is {best} samples late", ""
        like = fits[40] / float(np.dot(piece, piece))
        if not 0.9 < like < 1.1:
            return f"the sound at sample {at} is {like:.2f} times as loud", ""
    return None, f"{len(ours)} pictures, off by {same.mean():.2f} of 255, at most {same.max():.2f}; {told_apart} pairs told apart"


def one(name, program, silent, a):
    """A film out of one browser: what is wrong, and what there is to say. None: the app cannot be shown there."""
    profile, to = tempfile.mkdtemp(prefix=f"tmds-{name}-"), tempfile.mkdtemp(prefix="tmds-films-")
    if name == "Firefox":
        with open(os.path.join(profile, "user.js"), "w") as f:
            for pref in ('"browser.aboutwelcome.enabled", false', '"datareporting.policy.dataSubmissionEnabled", false', '"app.update.enabled", false', '"media.volume_scale", "0.0"', '"dom.webgpu.enabled", true'):
                f.write(f"user_pref({pref});\n")
    try:
        app.ghosts.clear()
        got = app.visit(name, program, profile, "/walk/?run=film" + ("&silent" if silent else ""), seconds=220)
        if got and "home" in got:
            return None
        if not got or got["failed"] or got["personal"] or not app.ghosts:
            return json.dumps(got, indent=1, ensure_ascii=False) if got else "NO ANSWER", ""
        film = os.path.join(to, f"{name}{'-silent' if silent else ''}.mp4")
        wav = film.replace(".mp4", ".wav") if len(app.ghosts) > 1 else None
        for file, body in zip([film, wav], app.ghosts):
            with open(file, "wb") as f:
                f.write(body)
        streams = probe(film)
        if len(streams) != (1 if silent else 2) or bool(wav) != silent:
            return f"it has {streams}, and {len(app.ghosts)} files", ""
        wrong, words = compare(film, wav, a.native)
        if a.keep:
            os.makedirs(a.keep, exist_ok=True)
            for file in filter(None, [film, wav]):
                shutil.copy(file, a.keep)
        return wrong, f"{words}\n  {got['steps']}\n  {len(app.ghosts[0])} bytes, {streams}"
    finally:
        for d in (profile, to):
            shutil.rmtree(d, ignore_errors=True)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("store")
    p.add_argument("--rom", required=True)
    p.add_argument("--native", required=True)
    p.add_argument("--only", help="one browser")
    p.add_argument("--keep", help="a folder outside the repository")
    p.add_argument("--port", type=int, default=PORT, help="where the pages come from; a free one if it is taken")
    a = p.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    app.server(a.store, None, a.rom, port=a.port)
    failed = 0
    for name, program in app.browsers():
        if a.only and a.only != name:
            continue
        for silent in (False, True):
            what = f"{name}{', as if it had no AAC' if silent else ''}"
            answer = one(name, program, silent, a)
            if answer is None:
                print(f"{name} cannot show the app here, so it has made no film")
                break
            wrong, words = answer
            failed += wrong is not None
            print(f"{what}:", f"FAILED: {wrong}" if wrong else f"ok. {words}")
    print("failed:", failed)
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
