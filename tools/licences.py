#!/usr/bin/env python3
"""The licence texts of the crates a download is built with, in one file.

    python tools/licences.py <out file> [target triple ...]

The crates are the normal and build dependencies of the game for the targets given (all the targets of Cargo.lock with
none), as `cargo metadata` resolves them; each one's licence, copying and notice files are copied from its sources. SDL
comes with its own licence inside the sdl3-src crate.
"""

import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
GAME = ("ssd-app", "ssd-android")
NAMES = ("license", "licence", "copying", "notice", "unlicense")


def packages(targets):
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    for target in targets:
        command += ["--filter-platform", target]
    data = json.loads(subprocess.run(command, cwd=ROOT, check=True, capture_output=True).stdout)
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    by_id = {package["id"]: package for package in data["packages"]}
    wanted = [p["id"] for p in data["packages"] if p["name"] in GAME and p["id"] in data["workspace_members"]]
    seen = set()
    while wanted:
        current = wanted.pop()
        if current in seen:
            continue
        seen.add(current)
        for dep in nodes[current]["deps"]:
            if any(kind["kind"] != "dev" for kind in dep["dep_kinds"]):
                wanted.append(dep["pkg"])
    # What comes from a registry or from git: the project's own crates and the vendored core have their licences apart.
    return sorted((by_id[i] for i in seen if by_id[i]["source"]), key=lambda p: (p["name"], p["version"]))


def licence_files(folder):
    found = [p for p in folder.iterdir() if p.is_file() and p.name.lower().startswith(NAMES)]
    sdl = folder / "SDL" / "LICENSE.txt"
    return sorted(found) + ([sdl] if sdl.is_file() else [])


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    out = pathlib.Path(sys.argv[1])
    parts = ["Third-party Rust crates and libraries in this download, with their licences.\n"]
    for package in packages(sys.argv[2:]):
        folder = pathlib.Path(package["manifest_path"]).parent
        parts.append(f"\n{'=' * 100}\n{package['name']} {package['version']}: {package['license'] or 'see below'}\n")
        if package["repository"]:
            parts.append(f"{package['repository']}\n")
        files = licence_files(folder)
        for path in files:
            parts.append(f"\n--- {path.name} ---\n{path.read_text(encoding='utf-8', errors='replace')}")
        if not files:
            authors = ", ".join(package["authors"]) or "the crate's authors"
            parts.append(f"\nNo licence file in the crate's sources. Authors: {authors}.\n")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("".join(parts), encoding="utf-8")
    print(f"{out}: {len(parts)} parts")


if __name__ == "__main__":
    main()
