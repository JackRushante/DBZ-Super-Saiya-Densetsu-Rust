# Writing a story chapter

A story chapter is a data pack: its own party, map, fights, scenes, dialogue and art, played in Remastered with its own
saves. This page goes through the steps with the first chapter, [`examples/story-trunks`](../../examples/story-trunks)
("The Boy from the Future"), as the worked example. Each step links the page that has every field and limit. Read
[`README.md`](README.md) first for what a pack is.

## Before you start

- You need your own ROM, cached once by the game (`--rom`), and the Rust toolchain for the `xtask` tools. The commands below
  run from the root of the repository.
- Nothing from the game goes into a repository: no extracted graphics, text or tables. A pack's files are made for the
  pack, the checks refuse a file that holds 16 bytes of the ROM, and the examples keep their art out of git.
- Write the story on paper first: where it starts, two or three places, the forced fights, what each one changes, and how
  it ends. Give each step an **extended flag**: this is how the chapter remembers where it is.

`story-trunks` is one path on one map:

| Step | Starts from | Sets |
|---|---|---|
| the intro (`082`) | the start of the map | flag 1 |
| the vanguard (`083`) | walking into the soldiers in the pass | flag 2 |
| the landing (`084`) | the landing site | flag 5, then flag 3 |
| Goku returns (`085`), Goku's test | the end of the landing | flag 4 |
| the warning and the end (`086`) | the end of the test | `chapter.end` |

## 1. The folder and the manifest

```
my-chapter/
  pack.toml
  chapters.toml
  triggers.toml
  tables.toml
  maps/       the Tiled maps
  scenes/     one file per scene
  text/       messages.toml
  art/        the HD pictures
```

```toml
[pack]
id = "story.mychapter"
name = "My chapter"
version = "0.1.0"
game = "A8CF4F2A"

[[chapters]]
file = "chapters.toml"

[[triggers]]
file = "triggers.toml"

[[tables]]
file = "tables.toml"
chapters = ["mychapter"]

[[messages]]
file = "text/messages.toml"
chapters = ["mychapter"]

[[map]]
id = 65
file = "maps/place.tmj"

[[scene]]
id = 87
file = "scenes/087-intro.scene"
```

**Scope and ids.** Give `chapters = [...]` to everything that takes it (tables, messages, faces, map art, map props,
features, pose variants), so that the pack leaves the main story and other chapters as they are
([README.md](README.md), "Chapter scope"). Scenes, maps, triggers and chapters take no scope: choose scene and map ids that
other chapters do not use, so that both packs can be on together. `story-trunks` has map `64`, scenes `82` to `86` and
messages `400` to `457`.

## 2. The chapter

`chapters.toml` says where the chapter begins and with whom ([chapters.md](chapters.md)).

```toml
[[chapter]]
id = "trunks"
name = "The Boy from the Future"
description = "A year after Namek, a huge ki falls toward Earth."
map = 64
leader = [704, 1792]
follower = [576, 1672]
party = [{ character = 1 }, { character = 2 }, { character = 3 }]   # the leader first
roster = [0, 9]                                                    # join later, by a scene
items = [{ object = 40, count = 2 }]
zeni = 200
```

- Without more keys, as here, the chapter is offered at once. `needs_completed = true` waits for the game to be finished;
  `needs_chapter = "<id>"` makes a sequel.
- Keep the `leader` on open ground: it is where a party goes back to if a later version of your map would strand it.
- Leave `level` out of the party to give a new start level 48. A player can also start with the levels of a main save.

**A new character** takes a free slot of the twelve, for this chapter only: the cast. Trunks is slot 9, with a name, a face,
a unit and a level curve. Take the slot from the [registry](chapters.md#the-registry), so that a character keeps it in later
chapters.

```toml
[[chapter.cast]]
slot = 9
name = "Trunks"
face = 150
unit = 105
cap = 100

[chapter.cast.curve]
hp = { a = 100, b = 25, c = 1.0 }
ki = { a = 11.5, b = 0, c = 1.0 }
bp = { a = 0, b = 180, c = 2.0 }
exp = { a = -390, b = 390, c = 2.0 }
tie = 9
```

## 3. The map

A pack map is painted in [Tiled](https://www.mapeditor.org/) with the game's own blocks ([maps.md](maps.md)).

```
cargo run --release -p xtask -- mod-tileset .work/tileset
```

writes the blocks of your ROM as a Tiled tileset, for painting only. Add the layers `blocks`, `objects`, `zones` and `start`,
and the properties `music_like`, `palette_like` and, if needed, `sprites_like`.

- Walls are walls because of their blocks. Put formations together as the original maps do, so that no rock is cut at a
  block's edge.
- A **zone** gives random battles: a `level` and one `group`, or up to eight in `groups` (`"112,113,113"`).
- A small map with one path is easy to script. `story-trunks` is 10 x 9 blocks: a corridor in the south, a pass in the
  east and a corridor in the north, harder towards the end.

For the HD picture of the map, `mod-map-art` assembles tiles from your installed HD art of the same blocks
([art.md](art.md), "A map's art from the original blocks"), or paint your own tiles of 1024 x 1024:

```toml
[[map_art]]
map = 64
tiles = "art/hd/maps/64/t{x}_{y}.webp"
```

## 4. Fighters, moves, groups and objects

`tables.toml` ([tables.md](tables.md)) holds `[[attack]]`, `[[unit]]`, `[[group]]` and `[[object]]` rows. New units start at
id `105`, attacks at `69`, groups at `112`, objects at `40`. Limit the file to the chapter, and keep a cast's unit below
`128`.

- A new unit borrows a battle picture with `sprite_like`; your art replaces it later (step 7).
- A new attack borrows its animation with `animation_like` (`0` to `64`).
- Make every unit for one level (`story-trunks` uses 48) and let the feature `enemy_scaling` move them with the party:

```toml
[[feature]]
name = "enemy_scaling"
random_offset = -3
boss_offset = 3
chapters = ["trunks"]
```

[features.md](features.md) also has `vegeta_obeys` and `super_saiyan_card`, which `story-trunks` uses.

## 5. Dialogue

[text.md](text.md) has the format and the budgets. You break the lines yourself: 20 cells on a dialogue page, 25 in the
narration box. New messages start at id `368`; `portrait` is a face index (your own start at `105`).

```toml
[[message]]
id = 410
window = "dialogue"
portrait = 155
pages = [["\"Halt, Earth", "worms! This road", "belongs to King", "Cold now.\""]]
```

## 6. Scenes and triggers

[scenes.md](scenes.md) is the scene language, [triggers.md](triggers.md) says when a scene starts. The vanguard of
`story-trunks` is the basic shape of a story fight:

```toml
[[trigger]]
map = 64
rect = [1536, 1040, 1024, 120]
when = ["flagx 1", "not flagx 2"]
scene = 83
```

```
scene vanguard:
    text 410
    text 411
    battle 115, $00, won
    end
won:
    flagx.set 2
    text 412
    end
```

- A rectangle holds the leader's position. To stop the party from walking past a fight, make it cross the whole path.
- A trigger that must run once needs a `not flagx N` condition, and its scene sets that flag when it is done. Without it,
  the trigger starts again each time the party comes back into its rectangle.
- A scene that goes straight on into another uses `scene <id>`. Also give the second one a trigger if a save can be made
  between them.
- After a battle in a scene that moved the party, load the map again with `gomap`.
- End the story with `chapter.end` (a `fade $8f` before it).

**Show the story places.** A prop is a picture on the map's HD art, shown while its flags hold: a ship, the enemies who wait.
The player sees them from afar and can train first ([chapters.md](chapters.md#props-on-the-map-map_prop)).

```toml
[[map_prop]]
map = 64
at = [2040, 1138]
file = "art/hd/props/captain.png"
when = ["not flagx 2"]
chapters = ["trunks"]
```

## 7. Art

A pack works before its art is finished: a new unit looks like the unit it borrows from. `mod-object-art <pack>` makes
placeholders for the pictures of new objects. The pictures of faces, objects and props, and the map's tiles, must exist for the pack to load.
[art.md](art.md) has every rule.

| Art | Entry | Size |
|---|---|---|
| portrait | `[[face]]` | 128 x 128 |
| object picture | `portrait` of an `[[object]]` | 128 x 128 |
| battle pose | `[[pose_variant]]` with `when = "unit N"` | the replaced picture plus `margin` on each side |
| special attack close-up | `[[pose_variant]]` with `art = "closeup"` | one figure facing the viewer |
| field figure | `[[pose_variant]]` of a `field-...` object, `when = "always"` | as a pose |
| map tiles | `[[map_art]]` | 1024 x 1024 per block of 256 x 256 |
| map prop | `[[map_prop]]` | each side a multiple of 4, up to 2048 |

All are at 4 times the game's resolution. To find the name of a picture that is on screen, use
`xtask shots ... --hd-scale 4 --gaps <dir>`.

A fighter has many poses, and some are only cut-outs seen at the screen's edge. Two tools find what is missing:

```
cargo run --release -p xtask -- mod-pose-cuts <art folder> --pack <installed HD pack> --likes <pack>/pose-likes.toml
cargo run --release -p xtask -- mod-art-audit <pack> --pack <installed HD pack> --planes <dir>
```

`mod-pose-cuts` makes the cut poses from the whole ones, and the poses that `pose-likes.toml` (optional) draws as another
([art.md](art.md#cut-poses-xtask-mod-pose-cuts)). It works on an art folder with `variants/index.json`; `story-trunks`
copies such a folder into the pack with `tools/mods/story-art.py`, which is written for that pack alone. `mod-art-audit` then
fails on a missing pose or close-up and on a picture drawn in another pose than the one it replaces.

**The art of the example is not in the repository.** To check or run `examples/story-trunks`, take the `art/` folder from the
released `story-trunks.ssdpack` (a zip file) and copy it into the example's folder.

## 8. Check and play

```
cargo run --release -p xtask -- mod-check <pack> --chapter <id>
cargo run --release -- --mode enhanced --mods <pack> --chapter <id>
```

The command line starts a chapter even while it is locked. `--chapter-again` replaces the chapter's save with a fresh start,
and `--chapter-from 1` takes the levels of main save slot 1. For a run without a window, `chapter-save` writes the starting
save and `shots` plays a script on it (the [developer guide](../DEVELOPER.md), "Headless reverse-engineering tools" and
"Saves").

Play it through at least this way:

- a new start, and a start from a high-level save;
- every forced fight, without using items, to judge the difficulty;
- walking everywhere before each fight, to find a way around a trigger;
- Save and Continue between the steps;
- the end, then **Start again**.

## 9. Share it

```
cargo run --release -p xtask -- mod-build <pack> my-chapter.ssdpack
```

Players install the file from the **Data packs** screen (**Y** on the title), with **Install a pack...**. Give every release a new `version`.
Saves go on across versions if you follow [chapters.md](chapters.md#when-a-pack-is-updated); save states made with other
pack data are not loaded.

Tell us about your chapter in an
[issue](https://github.com/JackRushante/DBZ-Super-Saiya-Densetsu-Rust/issues).
