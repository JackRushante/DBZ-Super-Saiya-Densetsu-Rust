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
are on together cannot use one id. `examples/story-trunks` uses `82` to `159` and `240` to `254`.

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
| `fade <value>` | the screen's brightness: `$8f` fades out, `$0f` fades in. On the field it changes the brightness alone (the original's command, a battle's fade, would also overwrite sprite tiles, the flying figure among them, and leave a battle's enemies drawn on the map) |
| `sound <n>`, `music <n>` | plays a sound or a song of the game |
| `theme <name>` | the music of the moment from here on: a theme, `off` (the game's own music) or `auto` (what the cues say), until the scene ends (`music.md`) |
| `jump <label>` | goes on at the label |
| `call <label>`, `return` | a subroutine, with one return place |
| `scene <id>` | goes on in another scene |
| `join <character>` | the character joins the party; one who is not there from the start needs a record (the chapter's `roster`) |
| `gravity <won>, <lost>` | the gravity capsule's selector, then the trial of the gravity chosen: a story battle, as `battle.lose`; a loss goes to `<lost>` with no Game Over (`gravity.md`) |
| `leave <character>` | the character leaves the party: the record goes back to the roster, the others close up, and the next one leads if the leader leaves. Nothing happens for a character who is not in the party, or who is the only member left |
| `battle <group>, $00, <won>` | a battle of the party against an encounter group (`tables.md`); goes to the label when the party wins |
| `battle.fleeable <group>, $00, <won>` | the same, with enemies that may run away |
| `battle.with <c1> [<c2> ...], <group>, <won>` | a battle with these characters alone, who enter with full HP and KI and keep what it gives them; the party is put back after it |
| `item.give <object>` | adds an object to the item list; the scene's own `text` says so |
| `item.take <object>` | removes one of the object from the item list, for a story object that is used up; nothing happens when the party has none |
| `item.room <n>, <full>` | goes on when the item list can take `n` more objects; else the game says "You can't carry any more." and the scene goes on at `<full>` ("A full bag", below) |
| `unit.set <character>, <unit>` | gives that party member another unit (stats row, commands, battle picture) |
| `unit.fuse <character>, <unit>` | the member becomes the stronger unit of a fusion, for good: the unit's commands and picture, and its HP, KI and BP as stats ("Fusions" below); the level and the EXP stay |
| `saiyan.next <character>` | that member starts the next battle as a Super Saiyan, with the pack's `super_saiyan_card` ([features.md](features.md)): the card names him and he is unlocked |
| `party.restore` | every member of the party is back at full HP and KI (the record's maximums), as a Senzu given to each; a slot with no member stays as it is |
| `flagx.set <n>`, `flagx.clear <n>` | sets or clears extended flag `0` to `2047` |
| `flagx.if <n>, <label>` | goes to the label when the extended flag is set |
| `setflag <n>`, `clrflag <n>`, `ifflag <n>, <label>` | the same for the game's story flags `0` to `127`, several of which the game itself uses |
| `gomap <figure>, <map>, <x>, <y>` | loads a map and places the party; with `<figure>` `$80` the walking figure is seen, with `$00` it is not (`triggers.md`) |
| `fly.to <x>, <y>` | flies the party over the map to the place a `gomap` with these numbers would give, with the original's flight |
| `rmobj <type>` | removes a map object |
| `poke <address>, <byte>` | writes one byte of work RAM, for what no command does (for example the walking figure, `triggers.md`) |
| `battle.lose <group>, $00, <won>, <lost>` | a story battle: as `battle`, but a loss goes to `<lost>` with no Game Over ("Story battles" below) |
| `battle.with.lose <c1> [<c2> ...], <group>, <won>, <lost>` | a story battle of these characters alone, as `battle.with` |
| `battle.hold <rounds>` | gives the story battle that follows an objective: after this many rounds, `1` to `255`, it ends as lost |
| `battle.until <percent>` | gives the battle that follows an objective: with the enemies' HP at this share, `1` to `99`, or below, it ends as won |
| `battle.until <percent>, <slot>` | the same, counting only the enemy in battle slot `0` to `4` (a boss with an escort) |
| `battle.drain <character>, <percent>` | gives the story battle that follows a heart virus: the character loses this share, `1` to `100`, of his maximum KI at the end of each round |
| `still <id>, <pan>` | shows the picture of the pack's `[[still]]` `<id>` full screen, under the dialogue ("Scene stills" below) |
| `still.off` | the still fades out |
| `chapter.end` | the chapter is completed (`chapters.md`, "The end of a chapter"); the last command of the story |
| `chapter.complete` | the chapter is completed and the party stays on the field: the scene goes on to its `end` |

Enemies do not flee a battle started by a pack's scene, except with `battle.fleeable`. A lost battle is a Game Over, as in
the game, except in a story battle. `battle.with`, `battle.lose` and `battle.with.lose` refuse the original's scripted
story groups.

## A full bag

The item list holds 24 objects, and `item.give` adds nothing to a full one: it shows the game's "You can't carry any
more." and the scene goes on. A gift must not be lost, so a scene asks with `item.room` before it gives, and sets the
gift's flag only after the `item.give`:

```
scene old_man:
    flagx.if 37, again
    item.room 1, full           # "You can't carry any more.", and on at full
    item.give 41
    flagx.set 37                # not set at full: the next talk gives it
full:
    end
again:
    end
```

A gift of a scene that plays once and goes on either way is kept for later: the scene sets a flag of its own at `<full>`,
and something the party can come back to (a person, or a thing on a map that is shown while the flag is set) gives it then.

## Story battles

A fight that the story may lose is `battle.lose` or `battle.with.lose`. Each has two labels:

- **Lost:** no Game Over. The scene goes on at `<lost>`. The EXP of the enemies that fell in the fight is paid to every
  fighter, those knocked out too, with the game's "XP gain" message and level-ups; with no enemy down there is no
  message. Then every member of the party, who fought or not, stands with full HP and KI, as after a senzu.
- **Won:** the scene goes on at `<won>`, and the party keeps what the battle left it, as after any won battle. A party
  strong enough to win a fight the story means to lose takes this way: give it its own line.

An ordinary `battle` lost in the same chapter is still a Game Over.

An **objective** ends a fight before one side has fallen. It is a command of its own, written right before the battle it
is for (the two objectives may stand together; no label or other command between), and it holds for that battle only:

- `battle.hold <rounds>`: the fight ends as **lost** once this many rounds are over. A round is one choice of cards
  and the actions that follow it. Only before `battle.lose` and `battle.with.lose`. A party that falls earlier has
  lost then; one that wins earlier has won.
- `battle.until <percent>`: the fight ends as **won** after an attack that leaves the enemies' HP, all of them
  together, at this percentage of their maximum HP or below. The enemies still standing give no EXP. Before any of
  `battle`, `battle.with`, `battle.lose` and `battle.with.lose`; before the first two a loss is still a Game Over.
  Not before `battle.fleeable`.
- `battle.until <percent>, <slot>`: the same, but only the enemy in battle slot `slot` counts, `0` to `4`: its HP against
  its own maximum. The slots are where the game puts a group's units (`tables.md`: one enemy in slot 0; two in slots 1
  and 2; three in 0, 3 and 4; four in 1 to 4; five in all). The escort may be at any HP. If that enemy is already down
  or the slot is empty, the game ends the fight as it would.
- `battle.drain <character>, <percent>`: the heart virus. At the end of each round the character's KI falls by this
  share of his maximum KI (at least 1, never below 0); he begins every round after the first with less. Nothing
  happens for a character who is not in the party or is down. Only before `battle.lose` and `battle.with.lose`, and it
  ends with that battle. It stands with the objectives in any order and works together with `hold`.

```
    battle.hold 3                       # hold out for three rounds
    battle.lose vanguard, $00, upset, held
held:
    text 440                            # the story as it is told
    end
upset:
    text 441                            # the party was strong enough to win
    item.give 40
    end
```

With `battle.with.lose` and none of the listed characters on record, there is no fight and the scene goes to `<lost>`.

For the positions of `gomap` and `fly.to`: the leader stands 128 pixels to the right of and 120 pixels below the numbers
given. With the figure byte `$00` (the walking figure hidden) the leader is placed a block (256 pixels) further east, out of
sight, once the map is on screen: a scene that ends on such a load leaves the player walking on from there. The last `gomap` of
a scene that does not go on to another must therefore be `$80`.

## Patterns that work

These come from `examples/story-trunks/scenes`.

**Reload the map after a battle** in a scene that has moved the party: the battle's return draws the map with the party
on screen, even where a `gomap` with `$00` had left it out, and a map load clears the map's object table. Use `$00` while the scene shows its figures, and `$80` on the last load, after which the player walks on.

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

## Fusions

`unit.fuse <character>, <unit>` is a fusion's jump in power: the member becomes the stronger unit for the rest of the
game (Piccolo with Kami). The unit is a `[[unit]]` of the pack (`tables.md`) with the fused figure's commands, class,
picture and stats; its row says how strong a member of the row's `level` is.

```
const piccolo = 2

scene fusion:
    text 500
    unit.fuse piccolo, 108
    text 501
    end
```

- The member takes the unit's commands, class and battle picture, as `unit.set` gives them, and the unit's HP, KI and BP as
  his maximum HP, maximum KI and BP. A member **above the row's level** gets them as a form gets them in the main story: HP
  and KI times `(L + 5) / (R + 5)`, BP times its cube, `L` the member's level and `R` the row's `level`. A row with
  no level is taken as it is. None of the three falls below what the member had.
- The level and the EXP stay, so the member goes on levelling from where he was. His HP and KI keep their share of the
  new maxima (half the HP before, half after; a member who stood still stands).
- It is permanent: a fight's end does not take the BP back, and a save and a load keep the unit and the stats.
- A character who is not in the party, and a unit with no row, change nothing. The unit's own `level` should be the level the
  fused figure is meant to be met at, since a member far above it is raised by the rise above.

## Scene stills

A still is a drawn picture of the pack (`[[still]]`, `art.md`, "Scene stills") that a scene shows over the whole screen,
with its dialogue over it.

```
const city_burns = 1

scene attack:
    still city_burns, right
    wait 30
    text 440
    text 441
    still.off
    wait 30
    end
```

- `<pan>` is the way the view moves across the picture: `right` (from its left side to its right), `left`, `up`, `down`,
  or `none` (the view stays in the middle). The numbers `0` to `4` are the same, in the order `none`, `right`, `left`,
  `up`, `down`. The words are pans in this operand only. A pan takes 600 frames (ten seconds) and then rests.
- The still fades in over the field in 30 frames, and `still.off` fades it out in 30. Both commands end at once: the
  scene goes on while the still fades, so put a `wait 30` after `still.off` when the field must be back before the next
  step. The fade and the pan move only while the scene runs.
- A `still` while another is on screen cuts to the new picture. For a fade between them, use `still.off`, `wait 30` and
  then the new `still`.
- What the game draws in its windows stays over the still: the messages, their text and the speaker's face (the pack's HD
  face, else the game's own). The map and the figures are under it. `fade` dims the still as it dims the game, and the
  commands that act on the map (`gomap`, `fly.to`, `join`) work under it.
- The still goes at once when the scene ends (`end`, `chapter.end`) and when a battle starts. After a battle, show it
  again if the scene needs it. A `scene <id>` keeps it.
- Only the Enhanced picture draws stills; the game itself draws nothing for them. Where the picture cannot be drawn
  (the HD art is turned off, or the file cannot be read) the screen is black under the windows. A frame shown without
  the Enhanced picture shows the field.
- A `still` that names an id no `[[still]]` of the set gives refuses the pack.
- A scene may have no `[[still]]` in the session it runs in (an entry limited to another chapter): the screen is then
  black.

