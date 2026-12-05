# Writing a story chapter

A story chapter is a data pack: its own party, map, fights, scenes, dialogue and art, played in Remastered with its own
saves. This page goes through the steps with the first chapter, [`examples/story-trunks`](../../examples/story-trunks)
("The Boy from the Future"), as the worked example. The same pack ("Story Chapters") holds a second chapter, "The
Androids". Its path: the island city (map `65`) and the wasteland (map `66`), with Android 19's fights and Vegeta's Super
Saiyan; the chase of Doctor Gero in the mountains (`67`) and down his lab, three floors by doors (the cave `68`, `77`,
`78` with the Proto Android, the awakening `69`); the mountain road (`70`), with the story losses to Androids 17, 18 and 16;
the countryside (`71`) and Goku's house (`73`); Kame House (`81`, `82`); the farm village (`79`) and the market town (`80`),
each with a fight across the way and a shop (`124`, `125`); Goku's recovery; the old town (`72`, its shop `126`); Karin's
Tower (`83`, `84`), the Lookout (`76`) and Seventeen; the time machine in the woods (`85`), where the chapter ends. Each step
links the page that has every field and limit. Read [`README.md`](README.md) first for what a pack is.

## Before you start

- You need your own ROM, cached once by the game (`--rom`), and the Rust toolchain for the `xtask` tools. The commands below
  run from the root of the repository.
- Nothing from the game goes into a repository: no extracted graphics, text or tables. A pack's files are made for the
  pack, the checks refuse a file that holds 16 bytes of the ROM, and the examples keep their art out of git.
- Write the story on paper first: where it starts, two or three places, the forced fights, what each one changes, and how
  it ends. Give each step an **extended flag**: this is how the chapter remembers where it is.

The first chapter of `story-trunks` goes from a town (map `86`) over the wasteland (`64`) to a crater (`90`):

| Step | Starts from | Sets |
|---|---|---|
| the intro (`082`) | the way into the wasteland | flag 1 |
| the vanguard (`083`) | walking into the soldiers in the pass | flag 2 |
| the landing (`084`) | the landing site | flag 5, then flag 3 |
| the way to the crater (`085`), the wait (`150`), Goku's pod (`151`) | the end of the landing | flags 67, 68 |
| the talk and Goku's test (`085` again) | the end of `151` | flag 4 |
| the warning (`086`), the time machine (`152`) | the end of the test | flag 69, `chapter.complete` |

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
other chapters do not use, so that both packs can be on together. `story-trunks` has maps `64` to `90` and `120` to `126`,
scenes `82` to `159` and `240` to `254`, and messages from `400` to `1399`.

**One pack, several chapters.** A pack may hold more than one chapter, which then share what their scopes give them.
`story-trunks` keeps its objects in a tables file of their own (`objects.toml`), limited to both chapters, while
`tables.toml` stays the first chapter's. A trigger that ends a chapter must not hold the chapter's start: the end leads
back into the chapter's save, which would end it again ([chapters.md](chapters.md#the-end-of-a-chapter)).

## 2. The chapter

`chapters.toml` says where the chapter begins and with whom ([chapters.md](chapters.md)).

```toml
[[chapter]]
id = "trunks"
name = "The Boy from the Future"
description = "A year after Namek, a huge ki falls toward Earth."
map = 86
leader = [384, 392]
follower = [256, 272]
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
- A small map with one path is easy to script. The wasteland of `story-trunks` (map `64`, 4 x 3 blocks) is a corridor in
  the south, a pass in the east and a corridor in the north, harder towards the end.
- **Not every block can be dressed.** The HD art of a block exists only for the blocks of the original maps whose art you
  name with `--from-map`; `mod-map-art` names the blocks that have none. With `--from-map 5 --from-map 0` the blocks `$00`
  to `$2C` (grass, sand, rocks, hills) are available; the world map's road block (`$4F`) is a wall across the block, not a
  road: build a road of sand blocks.
- **A house is a pair of rock blocks** with its door on the ground just below them, as in the island city; the interior is
  a small map of its own (maps 73 to 75 of `story-trunks`). Check on the real walk (`home.rs` has the tests) that every door,
  trigger and talking figure is on ground the party can reach.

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
- Keep a unit's name to 13 characters: the battle's lines wrap at spaces, and some have none before the name.
- Give the groups of the maps' zones `normal_attacks = true` ([tables.md](tables.md), "Encounter groups"): their enemies
  use the plain attack only, as random enemies do, and the bosses keep their moves.
- Make every unit for one level (`story-trunks` uses 48) and let the feature `enemy_scaling` move them with the party:

```toml
[[feature]]
name = "enemy_scaling"
random_offset = -3
boss_offset = 3
chapters = ["trunks"]
```

[features.md](features.md) also has `vegeta_obeys` and `super_saiyan_card`, which `story-trunks` uses. `super_saiyan_card` can name
Goku and Vegeta, each from an extended flag a scene sets, with a KI cost for each move of the form.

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
- While the leader stays in the rectangle of the trigger started last, no other trigger of the map starts
  ([triggers.md](triggers.md)). A scene for the arrival on a map takes a rectangle round the arrival, not the whole map,
  unless it leaves the map or the map has nothing else to start.
- A trigger that must run once needs a `not flagx N` condition, and its scene sets that flag when it is done. Without it,
  the trigger starts again each time the party comes back into its rectangle.
- A scene that goes straight on into another uses `scene <id>`. Also give the second one a trigger if a save can be made
  between them.
- After a battle in a scene that moved the party, load the map again with `gomap`.
- Keep every arrival (a door's, a `gomap`'s) at least 128 pixels from the map's right edge and 120 from its bottom:
  nearer, the screen shows past the map until the party walks.
- End the story with `chapter.end` (a `fade $8f` before it), or with `chapter.complete` when the party should go on
  walking the chapter's maps (`chapters.md`, "The end of a chapter").
- **Two things from a long chapter.** The image's directory holds 1 360 entries in all (it held 638 until the Androids chapter's third slice), and every message costs two (its list and
  its string), a scene one, a map two to four, a face one: a chapter of three slices and its city maps use over 700 (`mod-check` says "the
  directory of N entries needs..." when it is past). Keep the entries few: lines of one speaker that follow each other are
  one message of several pages; objects that start a scene, or are only there to be seen, carry one shared message; a
  scene that only says "not yet" is the first lines of the scene that goes on; a door (data) joins two maps better than a scene.
- **The size of random battles.** Give a zone's eight picks groups of one to five enemies in the original's shares (the
  example chapters: one enemy once, two, three and four twice each, five once). Larger groups run long: in the automated play
  a battle of two ran 3 000 to 8 000 frames, one of three or four 7 000 to 12 000.
- **Gifts and finds.** A figure that gives an item is an object a `[[machine]]` makes start a scene (`gravity.md`; the scene tests a
  flag with `flagx.if`, gives with `item.give` and sets the flag); a thing to find is a small `[[trigger]]` on a corner of the
  map with `not flagx N`, whose scene gives the item and sets the flag.
- **A full bag.** Before an `item.give` the scene asks with `item.room`, so that nothing is lost (`scenes.md`, "A full
  bag"). A gift of a scene that plays once is kept by someone the party can go back to: the story pack's is the gardener
  of the farm road (scene 147, flags 55 to 59). A test of the pack checks every gift of a chapter for it.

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
copies such a folder into the pack with `tools/mods/story-art.py`, which is written for that pack alone. A second folder, with the Androids chapter's faces, stills and object pictures, may follow the first on its command line. `mod-art-audit` then
fails on a missing pose or close-up and on a picture drawn in another pose than the one it replaces.

**The art of the example is not in the repository.** To check or run `examples/story-trunks`, take the `art/` folder from the
released `story-trunks.ssdpack` (a zip file) and copy it into the example's folder.

## 8. Check and play

```
cargo run --release -p xtask -- mod-check <pack> --chapter <id>
python tools/mods/map-verify.py <pack>
cargo run --release -- --mode enhanced --mods <pack> --chapter <id>
```

`map-verify.py` checks that the art, the walk and the spots of a pack's field-set maps agree
([art.md](art.md#checking-a-map-map-verifypy)).

The command line starts a chapter even while it is locked. `--chapter-again` replaces the chapter's save with a fresh start,
and `--chapter-from 1` takes the levels of main save slot 1, `--chapter-from <id>` those of that chapter's save. For a run without a window, `chapter-save` writes the starting
save and `shots` plays a script on it (the [developer guide](../DEVELOPER.md), "Headless reverse-engineering tools" and
"Saves").

Play it through at least this way:

- a new start, and a start from a high-level save;
- every forced fight, without using items, to judge the difficulty;
- walking everywhere before each fight, to find a way around a trigger;
- Save and Continue between the steps;
- the end, then **Start again**.

### Looking at the play test

The two story chapters are played to their end by ignored real-ROM tests (`androids_play_real_rom`,
`trunks_play_real_rom`). A play that goes on proves only that nothing stops it. With `SSD_FRAMES` the tests also look at
the game: they write the Enhanced picture the phone shows (744 x 478) every two seconds of walking and at every event
(a map load and 30 frames later, a scene's start, each page of text once written, a still on and off, a battle's first
picture, its command screen, each attack's first frame, a figure thrown back, a flight, the battle's end, the shop's
window, the gravity selector, the end of the chapter), each with a JSON file beside it (frame, events, map, leader, camera, message, battle group,
scene), under `<dir>/<chapter>/`.

```
SSD_ROM_PATH=... SSD_FRAMES=<dir> cargo test -p ssd-game --release --test androids_play_real_rom \
    --test trunks_play_real_rom -- --ignored --nocapture
python tools/review/visual-review.py <dir> --jobs 4
```

The frames need the converted HD pack the game made on its first Enhanced launch (`SSD_HD_PACK=<folder>` names another).
`SSD_FRAMES_EVERY` sets the frames of walking between two captures (120). Frames are made from the ROM: keep them out of
the repository.

**Exact checks.** Each captured frame is checked, and a failed check fails the test at its end (the lines are in
`<dir>/<chapter>/checks.txt`):

| Check | Fails when |
|---|---|
| E1 | the leader stands on a quarter of the map that is neither free nor a counter |
| E2 | on the field (not while talking, which darkens it), outside figures, props and windows, the picture is not the pack's HD art of the map at the camera, or a column of pixels differs from it (not in a shop) |
| E3 | a character stands beside or under the message window, or is written over its frame (the "more" mark apart; not in a shop) |
| E4 | a dialogue that names a portrait shows the window's paper, or one colour, in the portrait's box |
| E5 | a battle on a map with `[[battle_background]]` entries draws a layer the map declares no picture for, or the original's picture in its place (not on the battle's first frame) |

E2 compares the screen with the pack's art files: art that does not match the map's collision is found by
`tools/mods/map-verify.py` ([art.md](art.md), "Checking a map"). The checks are tried on small fixtures without a ROM
(`cargo test -p ssd-game --test look_checks`).

**Visual review** (a tool of the development repository, not in the public one). `visual-review.py` leaves out frames that look like one already kept, lays the others out 4 x 4 on
contact sheets with their labels, and gives each sheet to a small, cheap automatic reviewer (which may read that sheet
only) with a fixed checklist and what the pack says should be there; `tools/review/cast.toml` holds the cast and the
places of each chapter, so add yours there. It writes `review.json` and `review.md`: suspect frames, with the defect and
a confidence. Look at every suspect yourself: the reviewer reports things that are not defects, and misses some.
`--sheets-only` makes the sheets without a review.

Run both after any change to a chapter's maps, art, scenes or battles, and before any try on a phone.

## 9. Share it

```
cargo run --release -p xtask -- mod-build <pack> my-chapter.ssdpack
```

Players install the file from the **Data packs** screen (**Y** on the title), with **Install a pack...**. Give every release a new `version`.
Saves go on across versions if you follow [chapters.md](chapters.md#when-a-pack-is-updated); save states made with other
pack data are not loaded.

Tell us about your chapter in an
[issue](https://github.com/JackRushante/DBZ-Super-Saiya-Densetsu-Rust/issues).
