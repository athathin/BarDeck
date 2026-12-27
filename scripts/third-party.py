"""Writes THIRD-PARTY.md: what is built into bardeck.exe, and the licences it came with."""
import json, pathlib, re, subprocess

root = pathlib.Path(__file__).resolve().parent.parent
run = lambda *a: subprocess.run(["cargo", *a], cwd=root, check=True, capture_output=True, encoding="utf-8").stdout
target = "x86_64-pc-windows-msvc"
tree = run("tree", "-p", "bardeck-shell", "-e", "normal", "--target", target, "--prefix", "none", "--format", "{p}")
used = {tuple(l.split()[:2]) for l in tree.splitlines() if l.strip()}
packages = [p for p in json.loads(run("metadata", "--format-version", "1", "--filter-platform", target))["packages"] if (p["name"], "v" + p["version"]) in used and p["source"]]
origin = "BarDeck is a changed version of [Smooth](https://github.com/fursonek/smooth), copyright 2026 Smooth contributors, under the GNU GPL, version 3. It has been changed since 25 December 2026 by athathin; CHANGELOG.md says how."
out = ["# What others have written", "", origin, "", "These libraries are built into `bardeck.exe`. Where there is a choice of licences, the first of MIT and Zlib is used.", "", "| | | |", "|---|---|---|"]
texts = {}
for p in sorted(packages, key=lambda p: (p["name"], p["version"])):
    home = pathlib.Path(p["manifest_path"]).parent
    files = sorted(f for f in home.iterdir() if re.match(r"(?i)(licen[cs]e|copying)", f.name))
    mine = [f for f in files if re.search(r"(?i)mit|unicode", f.name)] or [f for f in files if f.name.lower() == "license"]
    assert mine, p["name"]
    out.append(f"| [{p['name']}]({p['repository']}) | {p['version']} | {p['license']} |")
    for f in mine:
        texts.setdefault(f.read_text("utf-8").replace("\r\n", "\n").strip(), []).append(p["name"])
for text, names in texts.items():
    out += ["", "## " + ", ".join(dict.fromkeys(names)), "", "```", text, "```"]
data = (root / "crates/core/data/LICENSE-unicode.txt").read_text("utf-8").replace("\r\n", "\n").strip()
out += ["", "## Names of the emoji, from Unicode", "", "```", data, "```"]
(root / "THIRD-PARTY.md").write_text("\n".join(out) + "\n", "utf-8", newline="\n")
print(len(packages), "libraries,", len(texts), "texts")
