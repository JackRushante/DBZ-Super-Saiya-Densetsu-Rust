# Data packs

A data pack changes the game in Enhanced mode, from files the game reads when it starts: maps, scenes, text, tables, art and
chapters. The Classic game is never changed by packs, and a pack holds no code: what data cannot express is a routine of the
game that a pack selects by name.

This page covers the pack itself, how a player installs and switches packs, and the index of the pages on each part.

## The pack

A pack is a folder with a `pack.toml` at its root, or the same folder as a `.ssdpack` zip (with `pack.toml` at the zip's root).
The manifest has one `[pack]` table, and the files of the pack's parts are named by the entries that follow it:

```toml
[pack]
id = "free.progression"                      # 3 to 64 of a-z, 0-9, '.', '_' and '-'; unique in a set
name = "Free progression"                    # the name the Data packs screen shows
version = "0.9.2"                            # major.minor.patch
game = "A8CF4F2A"                            # the CRC32 (hex) of the ROM the pack is for
author = "The project"                       # optional: who made the pack
description = "Story without level gates."   # optional: a few lines for the details window
# needs_game = "0.7.2"                        # optional: the oldest version of the game the pack works with

[[depends]]                                  # optional: a pack that must be in the set, at least at this version
id = "super.kaioken"
version = "1.0.0"
```

A pack that the checks refuse is not used. The checks read the ROM's CRC32 and size, the ids and versions, the files, the
slots every part fills, the data's fit in the image, and the dependencies; a refusal names the pack and the reason.

## Chapter scope

Some parts of a pack change what the main story shares: rows of the tables that replace original ones, faces, messages,
features and pose variants; and a chapter has scenes, maps, triggers and music cues of its own. Their entries can be
limited to chapters (`chapters.md`) with `chapters`, a list of chapter ids:

```toml
[[face]]
id = 9
hd = "art/hd/faces/trunks.png"
chapters = ["trunks"]                        # only in a session of the chapter `trunks`
```

An entry without `chapters` (or with an empty list) is part of every session. An entry with the list is part of a session of a
listed chapter only: in the main story, and in any other chapter, the game runs as if the pack did not have it. A chapter
session starts the game again, so its data and its HD art are built at its start.

| Entry | Takes `chapters` |
|---|---|
| `[[tables]]` (the whole file), `[[messages]]` (the whole file) | yes |
| `[[face]]`, `[[feature]]`, `[[pose_variant]]`, `[[map_art]]`, `[[map_prop]]`, `[[still]]`, `[[battle_background]]` | yes |
| `[[scene]]`, `[[map]]`, `[[triggers]]` (the whole file: its triggers, doors, shops and capsule) | yes |
| `[[themes]]` (the whole file: its cues and fallbacks, `music.md`) | yes |
| `[[data]]`, `[[chapters]]`, `[[track]]` | no |

- Two entries, of one pack or of two, may fill the same slot (a face index, a table row, a feature, an object's pose variant
  for one condition) when no session takes both: one for `trunks` and one for another chapter. Entries that share a session
  collide, and so does an entry without a scope with any other of its slot. One exception: a `[[feature]]` limited to
  chapters and another pack's global entry of the same feature do not collide; in those chapters the limited one replaces
  the global one.
- A scope names chapters that a pack of the set offers; any other id is refused, with the entry that names it.
- The checks read every entry, whatever its scope. What depends on the session (the fit in the image, the maps the triggers
  files of the session name, the shops) is checked for the main story or for the chapter a run starts (`--chapter`);
  `mod-check` and `mod-build` check the main story and every chapter of the set, `mod-check --chapter <id>` one.
- The strings of the messages are numbered for each session's own image.
- The set's id, which a replay records, is the same in every session.
- A chapter's cast (`chapters.md`, "The cast") is part of that chapter's sessions only; it takes no `chapters` list.

### Scenes, maps and triggers of a chapter

A session's image holds only its own scenes, maps and triggers files, so each chapter has the whole range of ids (scenes 82
to 255, pack maps 64 to 127) and the whole room of a session (255 triggers, 255 doors, 64 shops, the directory):

```toml
[[map]]
id = 91
file = "maps/gingertown.tmj"
chapters = ["cell"]

[[map]]
id = 67                                      # one map that two chapters cross
file = "maps/mountains.tmj"
chapters = ["androids", "cell"]

[[triggers]]
file = "triggers-cell.toml"
chapters = ["cell"]
```

- Two scenes, or two maps, may have the same id when no session takes both, as two entries of any slot.
- A number names the thing of that number **in the session**: a trigger's, a door's, a shop's or a machine's map (and a
  door's `to`), a chapter's `map`, the map of a `[[map_art]]`, `[[map_prop]]` or `[[battle_background]]`, and the map a field
  set is built for, mean the map of that id in the session; a trigger's `scene`, a door's `locked_scene` and a scene command
  that starts a scene mean the session's scene.
- A triggers file of the session that names a pack map the session does not have is refused, and so is a chapter whose
  `map` is not in its own session. An art entry of a map the session does not have is left out.
- An entry that names a map id given by two `[[map]]` entries of its sessions is refused: an art entry or a triggers file
  without `chapters`, when two chapters each have a map of that id, must say which chapters it is for.
- Doors are numbered for each session. A save keeps the place a door was entered from, and the way out finds the door it
  stands in by that place (`triggers.md`, "Doors"), so a save made before the pack limited its doors goes on.

## Installing a pack

Packs live in the `mods` folder of the data folder, `%LOCALAPPDATA%\dbz-ssd-recompiled\mods\` (the `SSD_DATA_DIR` variable
overrides the folder). Put a pack there as a folder or as a `.ssdpack` file:

    %LOCALAPPDATA%\dbz-ssd-recompiled\mods\free-progression\pack.toml
    %LOCALAPPDATA%\dbz-ssd-recompiled\mods\super-kaioken.ssdpack

A `.ssdpack` with HD art (faces, map tiles, pose variants, scene stills) is unpacked once into `cache\mods\` of the data folder, where
the Enhanced picture reads it.

A large map's art is hundreds of pictures, so opening and checking a pack reads no map tile and no pose variant: only the
start of each file, which gives its size. The pictures are read when they are unpacked or drawn. The game's check looks
for runs of the ROM's bytes in the other files only; `xtask mod-check` and `mod-build` look in these pictures too.

The Data packs screen's **Install a pack...** line installs a pack without opening the folder: A opens the system's file
picker (on Android the Storage Access Framework, where the mods folder is private to the app), and a file that is a pack is
copied into the mods folder as `<id>.ssdpack` (a file of the same id is replaced; at most 2 GiB). The screen says
"Installing..." while the file is copied. The pack joins the list, switched on unless the checks refuse it (the game takes
it when the set is applied, or when a chapter starts), with the cursor on its first open chapter, else on its line; a file
that is not a pack is refused and the screen says why.

In Enhanced mode (`ssd-recompiled --mode enhanced`) the Data packs screen opens from the title (Y), from the Android touch
MENU (on the title and the free field), and from Options, then Gameplay, then Data packs on the map. It lists every pack of
the folder:

- a filled box is a pack in use, an empty box one that is off, and a red cross one the checks refuse (its details say why;
  it stays off);
- the details window shows the pack's name, version, author, description, what it needs and its size;
- A switches the pack under the cursor on or off;
- Y held with Up or Down moves the pack in the order, which is the order the packs load in;
- X asks to apply the set. Apply checks it ("Applying..." on the screen), writes it and restarts the game to the title:
  save first, unsaved progress is lost. B goes back to where the screen was opened from;
- Select (Right Shift on a keyboard) uninstalls the pack under the cursor, after a Yes/No question: its file and installed
  files are removed and the list changes at once. Chapter saves are kept, and need the pack installed again to be played.
  A pack that is a folder is not removed from the screen: delete the folder.

The set is kept in `mods\mods.toml`, which names the enabled packs by id, in their load order:

    enabled = ["super.kaioken", "free.progression"]

A missing file enables none. A windowed run loads the set at its start. A pack of the set that the folder does not hold,
that does not open or that is refused by itself is left out and the others load; a set that is still refused is not used.
The start says which and why, and so does the Data packs screen. A start that takes more than a moment shows what it is
doing; the check of zipped packs is remembered (`cache\checked\`) until the game, the ROM, the chapter or a pack changes.

A pack is **installed** once: when **Install a pack...** copies it, or at the first start that finds it in the folder (on or
off), its files are unpacked into `cache\mods\<id>-<version>-<size>\` and it is checked, with a percent on screen. Switching
a pack off or on installs nothing. A start removes the installed files of a pack that is no longer in the folder or was
replaced by another version or size; an install cut short is done again.

The command line overrides the file: `--mods <folder or
.ssdpack>` (repeatable) runs the given packs, and `--no-mods` runs none. A run that does not persist (a headless run, a UI
snapshot, a benchmark or a replay) reads no set file.

## The parts of a pack

Each part has its own page. Its file is named in the manifest by a `[[...]]` entry. To make a chapter from nothing,
start with `writing-a-chapter.md`.

- `chapters.md`: the chapters a pack offers, the chapter session with its own saves, and the unlock;
- `tables.md`: the units, attacks, encounter groups and the characters' levels;
- `features.md`: the named features a pack selects, and their parameters;
- `forms.md`: the forms a fighter's card turns him into, with their numbers and drawbacks;
- `free-progression.md`: the enemies that follow the party's level, with the design and its numbers;
- `maps.md`: the maps, made in Tiled, and their collision;
- `scenes.md`: the scene language: cutscenes, forced battles and the chapter's flags;
- `triggers.md`: the triggers that start a pack's scenes, the doors, and the talk of the pack's maps;
- `shops.md`: the shops of a pack's maps, with their stock and prices;
- `gravity.md`: the gravity capsule: a machine on a pack map and a table of gravities with the strength, HP and EXP of each trial;
- `trials.md`: ladders of trials: fights in order that give levels, run by a scene;
- `text.md`: the messages and names;
- `music.md`: the themes of the moments, the songs that stand for them, and music packs with recorded tracks;
- `art.md`: the HD art of the pack's faces and maps, and its pose variants;
- `state.md`: the mod state a pack keeps in a save: the extended flags and the wide battle power.
