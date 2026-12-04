#!/usr/bin/env python3
"""Brings the art of `examples/story-trunks` into the pack: `python tools/mods/story-art.py <art folder>`.

Usage: `python tools/mods/story-art.py <art folder> [<androids folder>]`.

The art folder holds `variants/` (the pictures and `index.json`: a list of {art, file, set, when}), `faces/150.png` to
`155.png`, `159.png` and `objects/40.png` to `42.png` (all 128 x 128, with the black frame) and `props/*.png` (the pictures
of the map's props). The pictures are derived from the game's art: they are copied into the pack's `art/` folder, which git
ignores. The `[[pose_variant]]` entries at the end of `pack.toml` are written again from the index.

The optional second folder holds the Androids chapter's art, laid out as the pack's own `art/` folder
(`art/hd/...`, or `hd/...` directly): `faces/160.png` to `185.png` (172 to 174, the random enemies'
faces, are cut from their close-up variants when missing), `objects/medicine.png`, `remote.png`, `parts.png`,
`cape.png`, `stills/*.png`, `props/*.png` and `battle/*.webp` (the `[[battle_background]]` pictures), and, beside `art/`, `variants/` (pictures and `index.json`, as the Trunks
folder's, each entry naming its `chapters`): the chapter's pose variants. A picture named as a different one of the Trunks
folder's is placed as `<name>-<set>.png`. What it lacks is skipped, so the Trunks art is placed the same with or without it.
Trunks (unit 105) fights in both chapters, so his variants are written for both.

No map tile is copied, whatever an art folder holds: the HD art of a map is made from the map itself, by
`tools/mods/androids-map-art.py` (a tile kept from an older design would draw roofs where the collision is a street).
"""

import json
import shutil
import sys
from pathlib import Path

PACK = Path(__file__).resolve().parents[2] / "examples" / "story-trunks"
BEGIN = "# BEGIN pose variants (tools/mods/story-art.py)\n"
END = "# END pose variants\n"
OBJECTS = {40: "senzu", 41: "medkit", 42: "armor"}
ANDROID_FACES = range(160, 186)
# The faces of the random enemies (units 115 to 117) of the shops' clerk (175) and of the towns' people (176 to 180). Until the art folder has a painted
# picture, each is cut from a variant (a placeholder): face number -> (the variant, the square of the head in it).
CUT_FACES = {
    172: ("closeup-u115.png", (97, 0, 247, 150)),
    173: ("closeup-u116.png", (105, 0, 255, 150)),
    174: ("closeup-u117.png", (100, 0, 245, 145)),
    175: ("field-frieza-force-001-civilians.png", (8, 2, 52, 46)),
    # The people of the towns: a farm woman, a city woman, the nurse, a city man, Mr. Popo.
    176: ("field-frieza-force-010-civilians.png", (8, 0, 52, 44)),
    177: ("field-frieza-force-010-civilians.png", (9, 1, 51, 43)),
    178: ("field-frieza-force-010-civilians.png", (10, 2, 50, 42)),
    179: ("field-frieza-force-001-civilians.png", (9, 3, 51, 45)),
    180: ("field-frieza-force-001-civilians.png", (10, 4, 50, 44)),
}
CUT_BACKGROUND = (232, 24, 16, 255)
ANDROID_OBJECTS = ["medicine", "remote", "parts", "cape"]


def copy(source: Path, target: str) -> None:
    destination = PACK / target
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)


def androids(source: Path) -> str:
    """Places the Androids chapter's art from `source`; returns a count for the summary."""
    root = source / "art" / "hd"
    if not root.is_dir():
        root = source / "hd"
    count = {"faces": 0, "objects": 0, "stills": 0, "props": 0, "battle": 0}

    def place(kind: str, files, folder: str) -> None:
        for file in files:
            if file.is_file():
                copy(file, f"art/hd/{folder}/{file.name}")
                count[kind] += 1

    place("faces", [root / "faces" / f"{n}.png" for n in ANDROID_FACES], "faces")
    place("objects", [root / "objects" / f"{n}.png" for n in ANDROID_OBJECTS], "objects")
    place("stills", sorted((root / "stills").glob("*.png")), "stills")
    place("props", sorted((root / "props").glob("*.png")), "props")
    place("battle", sorted((root / "battle").glob("*.webp")), "battle")  # the [[battle_background]] pictures
    count["faces"] += cut_faces(source, root / "faces")
    return ", ".join(f"{n} {k}" for k, n in count.items())


def cut_faces(source: Path, painted: Path) -> int:
    """Makes the placeholder faces of `CUT_FACES` that `painted` lacks (needs Pillow); returns how many."""
    made = 0
    for number, (name, box) in CUT_FACES.items():
        closeup = source / "variants" / name
        if not closeup.is_file():  # the townspeople's figures may be in the pack alone
            closeup = PACK / "art" / "hd" / "variants" / name
        if (painted / f"{number}.png").is_file() or not closeup.is_file():
            continue
        from PIL import Image

        head = Image.open(closeup).convert("RGBA").crop(box).resize((120, 120), Image.LANCZOS)
        inner = Image.new("RGBA", (120, 120), CUT_BACKGROUND)
        inner.alpha_composite(head)
        face = Image.new("RGBA", (128, 128), (0, 0, 0, 255))
        face.paste(inner, (4, 4))
        destination = PACK / f"art/hd/faces/{number}.png"
        destination.parent.mkdir(parents=True, exist_ok=True)
        face.save(destination)
        made += 1
    return made


def variants(folder: Path, chapters: list[str]) -> list[dict]:
    """The index of `folder/variants`, each entry with its `chapters` (the given ones when it names none)."""
    index = folder / "variants" / "index.json"
    if not index.is_file():
        return []
    entries = json.loads(index.read_text(encoding="utf-8"))
    for entry in entries:
        entry.setdefault("chapters", chapters)
        entry["source"] = folder / "variants" / Path(entry["file"]).name
    return entries


def targets(index: list[dict]) -> None:
    """Gives each entry its `target` in the pack. Both folders' pictures go into one: a picture whose name another picture
    has already taken (the two chapters redraw the same field figures) gets its set in its name."""
    taken = {}
    for entry in index:
        name = Path(Path(entry["file"]).name)
        target = f"art/hd/variants/{name}"
        if taken.setdefault(target, entry["source"].read_bytes()) != entry["source"].read_bytes():
            target = f"art/hd/variants/{name.stem}-{entry['set']}{name.suffix}"
        entry["target"] = target


def main(art: Path, android_art: Path | None = None) -> None:
    index = variants(art, ["trunks"])
    for entry in index:
        if entry["when"] == "unit 105":
            entry["chapters"] = ["trunks", "androids"]
    if android_art is not None:
        index += variants(android_art, ["androids"])
    targets(index)
    blocks = []
    shown = None
    for entry in sorted(index, key=lambda e: (e["set"], e["art"])):
        target = entry["target"]
        copy(entry["source"], target)
        if entry["set"] != shown:
            shown = entry["set"]
            blocks.append(f"# {shown}\n")
        blocks.append(
            f'[[pose_variant]]\nart = "{entry["art"]}"\nwhen = "{entry["when"]}"\nfile = "{target}"\n'
            f'margin = 0\nchapters = {json.dumps(entry["chapters"])}\n'
        )
    for face in [*range(150, 156), 159]:
        copy(art / "faces" / f"{face}.png", f"art/hd/faces/{face}.png")
    for number, name in OBJECTS.items():
        copy(art / "objects" / f"{number}.png", f"art/hd/objects/{name}.png")
    props = sorted((art / "props").glob("*.png"))
    for prop in props:
        copy(prop, f"art/hd/props/{prop.name}")

    manifest = PACK / "pack.toml"
    text = manifest.read_text(encoding="utf-8")
    block = BEGIN + "\n".join(blocks) + END
    if BEGIN in text:
        head, rest = text.split(BEGIN, 1)
        text = head + block + rest.split(END, 1)[1]
    else:
        text = text.rstrip("\n") + "\n\n" + block
    manifest.write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(index)} pose variants, 7 faces, {len(OBJECTS)} object pictures, {len(props)} props into {PACK}")
    if android_art is not None:
        print(f"Androids: {androids(android_art)}")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    main(Path(sys.argv[1]), Path(sys.argv[2]) if len(sys.argv) == 3 else None)
