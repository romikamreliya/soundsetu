"""Collect the licenses of all Rust packages in the app: assets/licenses/rust.txt.

Run it after changing a Cargo.toml: python tool/licenses.py (in app). Flutter adds the licenses of
Dart packages by itself.
"""

import json
import pathlib
import subprocess

TARGETS = ["x86_64-pc-windows-msvc", "aarch64-linux-android", "armv7-linux-androideabi", "x86_64-linux-android"]
APP = pathlib.Path(__file__).parent.parent

packages = {}
for target in TARGETS:
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
    data = json.loads(subprocess.run(command, cwd=APP / "rust", check=True, capture_output=True).stdout)
    used = {node["id"] for node in data["resolve"]["nodes"]}
    packages |= {p["id"]: p for p in data["packages"] if p["id"] in used and p["source"]}

texts = {}
for p in packages.values():
    folder = pathlib.Path(p["manifest_path"]).parent
    files = [f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICEN", "COPYING", "NOTICE", "UNLICENSE"))]
    found = [f.read_text("utf8", "replace").strip().replace("\r\n", "\n") for f in sorted(files)]
    text = "\n\n".join(found) or f"License: {p['license']}\nAuthors: {', '.join(p['authors']) or p['name']}\n{p['repository'] or ''}"
    if not found:
        print("no license file:", p["name"], p["license"])
    texts.setdefault(text, set()).add(p["name"])

# name, name ... / empty line / text / a line of 80 minus signs
parts = ["\n".join(sorted(names)) + "\n\n" + text for text, names in texts.items()]
out = APP / "assets/licenses/rust.txt"
out.parent.mkdir(exist_ok=True)
out.write_text(("\n" + "-" * 80 + "\n").join(sorted(parts)) + "\n", "utf8", newline="\n")
print(len(packages), "packages,", len(parts), "texts,", out.stat().st_size // 1024, "KB")
