"""Writes crates/core/data/emoji.txt from the lists of Unicode.

python emoji.py <emoji-test.txt> <annotations.json of cldr-annotations-full, en>
A line that starts with # begins a group. Others: the emoji, its name, more words to find it by, and the one with a skin tone.
"""
import json, pathlib, re, sys

test, notes = (pathlib.Path(p).read_text("utf-8") for p in sys.argv[1:3])
notes = json.loads(notes)["annotations"]["annotations"]
LIGHT, TONES, VS = "\U0001F3FB", re.compile("[\U0001F3FB-\U0001F3FF]"), "\ufe0f"
groups, toned, group, sub = {}, {}, "", ""
for line in test.splitlines():
    if m := re.match(r"# (group|subgroup): (.*)", line):
        if m[1] == "group":
            group = m[2]
        else:
            sub = m[2]
    # Windows has no pictures for the flags of countries.
    elif (m := re.match(r"([0-9A-F ]+?) +; fully-qualified +# \S+ E[\d.]+ (.+)", line)) and sub not in ("country-flag", "subdivision-flag"):
        text = "".join(chr(int(c, 16)) for c in m[1].split())
        plain = TONES.sub("", text).replace(VS, "")
        if not TONES.search(text):
            groups.setdefault(group, []).append((text, m[2]))
        elif set(TONES.findall(text)) == {LIGHT}:
            toned.setdefault(plain, text)
out = []
for name, all in groups.items():
    out.append("#" + name)
    for text, called in all:
        plain = text.replace(VS, "")
        words = (notes.get(plain) or notes.get(text) or {}).get("default", [])
        have = set(re.findall(r"\w+", called.lower()))
        more = dict.fromkeys(w for k in words for w in re.findall(r"[^\W_]+", k.lower()) if w not in have)
        out.append("\t".join([text, called, " ".join(more), toned.get(plain, "")]).rstrip("\t"))
to = pathlib.Path(__file__).resolve().parent.parent / "crates/core/data/emoji.txt"
to.write_text("\n".join(out) + "\n", "utf-8", newline="\n")
print(sum(map(len, groups.values())), "emoji,", len(toned), "with tones,", to.stat().st_size, "bytes")
