# Scenes in data packs

A scene is a short script: dialogue, waits, fades, the party joining, walking or flying, forced battles and the story's
flags. A pack writes its scenes in the scene language, a text form of the game's own scene bytecode with a few commands of
its own. A scene starts from a trigger (`triggers.md`), from another scene, or from an object's talk in the original.

This page covers what a chapter needs. The engine and the full list of the original's commands are described in
`docs/re/data/scenes.md`.

## The manifest

```toml
[[scene]]
id = 82
file = "scenes/082-intro.scene"
```

The `id` is `0` to `255`. The game's own scenes are `0` to `81`: **a new scene takes an id from `82` up** (a lower one
replaces an original scene). A `[[scene]]` entry takes no `chapters` list (`README.md`, "Chapter scope"), so two packs that
are on together cannot use one id. `examples/story-trunks` uses `82` to `86`.

## The file

```
# The vanguard holds the way. A won battle opens it.
const captain_group = 115
flag path_open = 2            # an extended flag, used by flagx.set below

scene vanguard:
    text 410
    battle captain_group, $00, won
    end
won:
    flagx.set path_open
    text 412
    end
```

- One command to a line; `#` starts a comment.
- `const <name> = <number>` and `flag <name> = <number>` declarations come first, then one `scene <name>:` line.
- A label is `<name>:` on a line of its own. Names are lowercase letters, digits and `_`, and do not start with a digit.
- Numbers are decimal (`12`) or hexadecimal (`$0c`).
- Operands are separated by commas. The fighters of `battle.with` are one operand, separated by spaces.

A script that does not assemble refuses the pack, with the line and the column.

## The commands a chapter uses

| Command | What it does |
|---|---|
| `end` | the scene is over; every path of a script ends with it (or with `chapter.end`) |
| `text <message>` | shows a message of the pack (`text.md`) and waits until it is closed |
| `wait <frames>` | waits, `0` to `255` frames |
| `fade <value>` | the screen's brightness: `$8f` fades out, `$0f` fades in |
| `sound <n>`, `music <n>` | plays a sound or a song of the game |
| `jump <label>` | goes on at the label |
| `call <label>`, `return` | a subroutine, with one return place |
| `scene <id>` | goes on in another scene |
| `join <character>` | the character joins the party; one who is not there from the start needs a record (the chapter's `roster`) |
| `battle <group>, $00, <won>` | a battle of the party against an encounter group (`tables.md`); goes to the label when the party wins |
| `battle.fleeable <group>, $00, <won>` | the same, with enemies that may run away |
| `battle.with <c1> [<c2> ...], <group>, <won>` | a battle with these characters alone, who enter with full HP and KI and keep what it gives them; the party is put back after it |
| `item.give <object>` | adds an object to the item list; the scene's own `text` says so |
| `unit.set <character>, <unit>` | gives that party member another unit (stats row, commands, battle picture) |
| `flagx.set <n>`, `flagx.clear <n>` | sets or clears extended flag `0` to `2047` |
| `flagx.if <n>, <label>` | goes to the label when the extended flag is set |
| `setflag <n>`, `clrflag <n>`, `ifflag <n>, <label>` | the same for the game's story flags `0` to `127`, several of which the game itself uses |
| `gomap <figure>, <map>, <x>, <y>` | loads a map and places the party; with `<figure>` `$80` the walking figure is seen, with `$00` it is not (`triggers.md`) |
| `fly.to <x>, <y>` | flies the party over the map to the place a `gomap` with these numbers would give, with the original's flight |
| `rmobj <type>` | removes a map object |
| `poke <address>, <byte>` | writes one byte of work RAM, for what no command does (for example the walking figure, `triggers.md`) |
| `chapter.end` | the chapter is completed (`chapters.md`, "The end of a chapter"); the last command of the story |

Enemies do not flee a battle started by a pack's scene, except with `battle.fleeable`. A lost battle is a Game Over, as in
the game. `battle.with` refuses the original's scripted story groups.

For the positions of `gomap` and `fly.to`: the leader stands 128 pixels to the right of and 120 pixels below the numbers
given.

## Patterns that work

These come from `examples/story-trunks/scenes`.

**Reload the map after a battle** in a scene that has moved the party: coming back from the battle, the field is not drawn
as it was. Use `$00` while the scene shows its figures, and `$80` on the last load, after which the player walks on.

```
won:
    flagx.set 3
    gomap $80, 64, 896, 392
    text 429
```

**Flight.** The effects and sounds around `fly.to` are those of the original's flights; a `gomap` to the same place after
the landing redraws the field. The flight crosses walls, so land where the party can walk.

```
    effect $09
    zero $01db
    sound $08
    fly.to 1728, 880
    sound $88
    effect $0a
    gomap $80, 64, 1728, 880
```

**An actor for a scene** is a map object that the scene writes into the map's object table in work RAM (`$1180`, 7 bytes
per object: `$80` plus the record's type, the record plus `$30`, x as two bytes low first, y the same, and `0`).
`rmobj` takes the type. A map load and the end of a battle clear the table. See `084-landing.scene` for a commented
example, and `art.md`, "Field figures", for the records that are drawn well on a pack map. A figure that should stand on
the map before the story gets there is a prop (`chapters.md`, "Props on the map").

**Do not rely on a party slot's number.** The game drops knocked-out members and moves the others up, so name a character
(`unit.set`, `join`, `battle.with`) instead of poking a record.
