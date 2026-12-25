"""The licences of all libraries and fonts that are in a program of ours, out of the packages themselves (docs/app.md, "Licences").

    python tools/licences.py crates/tmds-app/dist    # after `trunk build`: licences.html, and Rust's own page beside it
    python tools/licences.py                         # only looks whether all is well, as CI does

Where a package leaves the choice, one licence is chosen, and its text has to be there. The texts of the others are left out: they do not apply.

It stops if a package has a licence that nobody has read yet, brings a font that nobody has looked at, has no text of the licence that was chosen, or brings the
text of one that it does not name. Only Python's own library is needed.
"""

import argparse
import html
import json
import os
import re
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# All of these allow passing a program on, if their text comes along. Another one has to be read by somebody before it is added here. The first one that a package
# offers is chosen: those that name the people come before those that name nobody. Beside each: what its text says and no other does.
FINE = {
    "MIT": r"free of charge, to any person obtaining a copy of this software and associated",
    "MIT-0": r"free of charge, to any person obtaining a copy of this software and associated",
    "ISC": r"permission to use, copy, modify, and(/or| or)? distribute this software for any purpose",
    "BSD-2-Clause": r"redistribution and use in source and binary forms",
    "BSD-3-Clause": r"redistribution and use in source and binary forms",
    "Zlib": r"altered source versions must be plainly marked",
    "BSL-1.0": r"boost software license",
    "Unicode-3.0": r"unicode license v3",
    "OFL-1.1": r"sil open font license",
    "Ubuntu-font-1.0": r"ubuntu font licence",
    "Apache-2.0": r"apache license,? version 2\.0",
    "Apache-2.0 WITH LLVM-exception": r"llvm exceptions? to the apache 2\.0 license",
    "0BSD": r"permission to use, copy, modify, and(/or| or)? distribute this software for any purpose",
    "CC0-1.0": r"cc0 1\.0 universal",
    "Unlicense": r"free and unencumbered software released into the public domain",
}
# These ask for more than their text. Never chosen, and never to be overlooked.
OTHERS = {"GPL": r"gnu (lesser |affero )?general public license"}
# Packages that bring fonts, with the names of the texts about them. Their own licence need not say it: sctk-adwaita (Linux) only says MIT.
FONTS = {
    "epaint_default_fonts": r"fonts[\\/].*\.txt",
    "sctk-adwaita": None,
}
CANTARELL = """The font Cantarell in it:
Copyright (c) 2009-2011, Understanding Limited (dave@understandinglimited.com),
Copyright (c) 2010-2011, Jakub Steiner (jimmac@gmail.com).
This Font Software is licensed under the SIL Open Font License, Version 1.1: the text that begins with "SIL OPEN FONT LICENSE" below."""
# Somebody has looked, and the owner has to decide (docs/studio/downloads.md, "What the owner decides"). Until then nothing with these is given to anybody.
OPEN = {
    "wayland-protocols-plasma": "its blur.xml, which winit uses, so that it is in our program, is under LGPL-2.1-or-later",
}
# Their texts name nobody, so one that another package has will do.
STANDARD = ("Apache-2.0", "BSL-1.0", "OFL-1.1")


def run(*command):
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True, encoding="utf-8").stdout


def says(text):
    """Which licences are in a text, by their own words."""
    plain = re.sub(r"[\s*#=_-]+", " ", text.lower())
    return {name for name, words in {**FINE, **OTHERS}.items() if re.search(words, plain)}


def offers(expression):
    """What a package lets one choose from, for each part that has to be kept: "(MIT OR Apache-2.0) AND OFL-1.1" is [[MIT, Apache-2.0], [OFL-1.1]]."""
    parts = re.sub(r"[()]", "", expression.replace("/", " OR ")).split(" AND ")
    return [[one.strip() for one in part.split(" OR ")] for part in parts]


def packages(target, roots, features=()):
    """Everything that is in these programs of ours for this system, but not what only helps to build them."""
    of = [word for root in roots for word in ("-p", root)]
    of += [word for one in features for word in ("--features", one)]
    listed = run("cargo", "tree", "--locked", "--target", target, *of, "-e", "normal,no-proc-macro", "--prefix", "none", "-f", "{p}")
    names = {tuple(line.split(" ")[:2]) for line in listed.splitlines() if line.strip()}
    all_ = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1"))["packages"]
    others = [p for p in all_ if (p["name"], "v" + p["version"]) in names and p["source"]]
    return sorted(others, key=lambda p: (p["name"], p["version"]))


def texts_of(package):
    """What the package itself says about its licences, and about its fonts."""
    folder = os.path.dirname(package["manifest_path"])
    files = [os.path.relpath(os.path.join(way, n), folder) for way, _, names in os.walk(folder) for n in names]
    # What is only there for tests and examples is not in the program.
    files = [f for f in files if not re.match(r"(?i)(tests?|examples?|docs?|benches)[\\/]", f)]
    has_fonts = any(re.search(r"(?i)\.(ttf|otf|ttc|woff2?)$", f) for f in files)
    if has_fonts and package["name"] not in FONTS:
        sys.exit(f"{package['name']} brings a font: find its licence, and add it to FONTS")
    about = r"(?i)(licen[cs]e|copying|notice|copyright|unlicense)"
    of_fonts = FONTS.get(package["name"])
    own, fonts = [], []
    # In the same order on every system.
    for f in sorted(files, key=lambda f: f.replace("\\", "/")):
        is_fonts = bool(of_fonts and re.fullmatch(of_fonts, f))
        if is_fonts or re.match(about, os.path.basename(f)):
            with open(os.path.join(folder, f), encoding="utf-8", errors="replace") as t:
                (fonts if is_fonts else own).append((os.path.basename(f), t.read().replace("\r\n", "\n").strip("\n")))
    if package["name"] == "sctk-adwaita":
        fonts.append(("", CANTARELL))
    return own, fonts


def collect(target, roots, practice=False, features=()):
    """The packages, each with the licences that were chosen and the numbers of its texts, and the texts, each once. The first one has the number 1.

    `practice`: what comes of it is given to nobody, so an open question is only said."""
    all_ = packages(target, roots, features)
    texts = {p["id"]: texts_of(p) for p in all_}
    numbers, order = {}, []

    def number(text):
        key = re.sub(r"\s+", " ", text)
        if key not in numbers:
            order.append(text)
            numbers[key] = len(order)
        return numbers[key]

    def standard(name):
        """The licence itself, out of a package that has it, and nothing else in it."""
        for own, fonts in texts.values():
            for _, text in own + fonts:
                if says(text) == {name} and len(text) > 1000:
                    return text
        sys.exit(f"no package has the text of {name}")

    listed = []
    for p in all_:
        name = f"{p['name']} {p['version']}"
        own, fonts = texts[p["id"]]
        own_say, fonts_say = (set().union(*(says(t) for _, t in some)) for some in (own, fonts))
        parts = offers(p["license"] or "?")
        chosen, mine = [], []
        for part in parts:
            fits = [n for n in FINE if n in part]
            if not fits:
                sys.exit(f"{name}: nobody has read this licence yet: {p['license']}")
            # Packages forget their texts, egui's all do. Those of fonts are not theirs.
            there = next((n for n in fits if n in own_say), None) or next((n for n in fits if n in fonts_say and n in ("OFL-1.1", "Ubuntu-font-1.0")), None)
            one = there or next((n for n in fits if n in STANDARD), None)
            if one is None:
                sys.exit(f"{name}: there is no text of {' or '.join(fits)} in it")
            chosen.append(one)
            if there is None:
                mine.append(standard(one))
        # Beside a chosen one there may be what belongs to every choice: who has made it, and what is by others.
        for file, text in own:
            named = says(text)
            if "GPL" in named and "GPL" not in (p["license"] or ""):
                if p["name"] not in OPEN:
                    sys.exit(f"{name}: {file} is a licence that it does not name. Somebody has to look what it is about")
                if not practice:
                    sys.exit(f"{name}: {OPEN[p['name']]}. The owner has to decide")
                print(f"NOT DECIDED, so this is for practice only: {name}: {OPEN[p['name']]}")
            if not named or named & set(chosen) or re.search(r"(?i)third.?party|notice", file):
                mine.append(text)
        mine += [text for _, text in fonts]
        if p["name"] == "sctk-adwaita":
            mine.append(standard("OFL-1.1"))
        listed.append((p, chosen, sorted({number(t) for t in mine})))
    return listed, order


def page(listed, texts):
    """All of it as one page that needs nothing else."""
    with open(os.path.join(ROOT, "LICENSE"), encoding="utf-8") as f:
        ours = f.read().replace("\r\n", "\n").strip()
    rows = []
    for p, chosen, numbers in listed:
        name = html.escape(f"{p['name']} {p['version']}")
        where = p["repository"] or ""
        if where.startswith("https://"):
            name = f'<a href="{html.escape(where)}" rel="noreferrer">{name}</a>'
        at = ", ".join(f'<a href="#t{n}">{n}</a>' for n in numbers)
        choice = "" if all(len(part) == 1 for part in offers(p["license"])) else f", chosen out of {p['license']}"
        rows.append(f"<li>{name}: {html.escape(' and '.join(chosen) + choice)}. Text {at}</li>")
    all_ = [f'<h3 id="t{n}">Text {n}</h3>\n<pre>{html.escape(t)}</pre>' for n, t in enumerate(texts, 1)]
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="color-scheme" content="light dark">
  <title>Libraries and fonts in the TrackMania DS toolkit</title>
  <style>
    body {{ font: 16px/1.5 system-ui, sans-serif; max-width: 52rem; margin: 0 auto; padding: 1.5rem 1.25rem 3rem; }}
    pre {{ white-space: pre-wrap; overflow-wrap: anywhere; font-size: .85rem; border-left: 3px solid #8886; padding-left: .8rem; }}
    li {{ overflow-wrap: anywhere; }}
  </style>
</head>
<body>
  <h1>Libraries and fonts in the toolkit</h1>
  <p>The TrackMania DS toolkit on this website is made with {len(listed)} libraries, and the fonts in them. Thank you to everybody who has made them. Their
    licences are below, each once. Many can be used under one licence or another; then it says which one we have chosen.</p>
  <p>It is written in Rust, whose own library has <a href="licences-rust.html">a page of its own</a> (large).</p>
  <h2>The toolkit itself</h2>
  <pre>{html.escape(ours)}</pre>
  <h2>Libraries</h2>
  <ul>
{chr(10).join(rows)}
  </ul>
  <h2>Texts</h2>
{chr(10).join(all_)}
</body>
</html>
"""


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("dist", nargs="?", help="the folder of the built website")
    a = p.parse_args()
    listed, texts = collect("wasm32-unknown-unknown", ["tmds-app"])
    made = page(listed, texts)
    rust = os.path.join(run("rustc", "--print", "sysroot").strip(), "share", "doc", "rust", "COPYRIGHT-library.html")
    if not os.path.isfile(rust):
        sys.exit(f"Rust's own licences are not where they were: {rust}")
    print(f"{len(listed)} libraries, {len(texts)} texts, {len(made.encode())} bytes")
    if a.dist:
        with open(os.path.join(a.dist, "licences.html"), "w", encoding="utf-8", newline="") as f:
            f.write(made)
        shutil.copyfile(rust, os.path.join(a.dist, "licences-rust.html"))


if __name__ == "__main__":
    main()
