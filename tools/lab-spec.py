"""Writes launcher/src/ui/lab.json: the title's untested settings (the `untested(...)` rows of
crates/hle-game/src/settings.rs) for the launcher's Lab tab, each with its key, words and values.

    python -I tools/lab-spec.py            write it
    python -I tools/lab-spec.py --check    exit 1 if it is not what the settings say now

The launcher's tests check the same (lab::tests).
"""
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SETTINGS = ROOT / "crates" / "hle-game" / "src" / "settings.rs"
OUT = ROOT / "launcher" / "src" / "ui" / "lab.json"

ROW = re.compile(r'^\s*untested\("([^"]+)", "((?:[^"\\]|\\.)*)", "((?:[^"\\]|\\.)*)", [^,]+, Kind::\w+, (.+), When::(\w+)(?:\("(?:[^"\\]|\\.)*"\))?\),\s*$')
CHOICE = re.compile(r'c\("([^"]+)", [^)]*\)')
CONST = re.compile(r'^const (\w+): &\[Choice\] = (&\[.*\]);\s*$')


def group(key):
    # As the F10 menu's untested tabs (crates/hle-system/src/settings/look.rs, untested_tab).
    if "shadow" in key or key.startswith("rt_"):
        return "Shadows"
    if key.startswith("water") or key.startswith("volumetrics"):
        return "Water and air"
    if (key.startswith("tex_") or any(w in key for w in ("lod", "texture", "mip", "cull", "decoration"))
            or key == "object_detail_distance"):
        return "Textures and distance"
    return "Quality"


def rows():
    text = SETTINGS.read_text(encoding="utf-8")
    consts = {m.group(1): m.group(2) for m in map(CONST.match, text.splitlines()) if m}
    out = []
    for line in text.splitlines():
        m = ROW.match(line)
        if not m:
            continue
        key, label, about, choices, when = m.groups()
        choices = consts.get(choices.strip(), choices)
        values = CHOICE.findall(choices)
        if not values:
            raise SystemExit(f"{key}: no values read from {choices!r}")
        unescape = lambda s: s.replace('\\"', '"').replace("\\\\", "\\")
        out.append({"key": key, "label": unescape(label), "about": unescape(about), "group": group(key),
                    "values": values, "live": when in ("Now", "Reset")})
    return out


def main():
    data = json.dumps(rows(), ensure_ascii=False, indent=1) + "\n"
    if "--check" in sys.argv:
        same = OUT.exists() and OUT.read_text(encoding="utf-8") == data
        print("lab.json is up to date" if same else "lab.json differs: run tools/lab-spec.py")
        sys.exit(0 if same else 1)
    OUT.write_text(data, encoding="utf-8", newline="\n")
    print(f"{OUT.relative_to(ROOT)}: {len(json.loads(data))} settings")


if __name__ == "__main__":
    main()
