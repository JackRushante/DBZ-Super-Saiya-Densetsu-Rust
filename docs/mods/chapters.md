# Chapters in data packs

A data pack can offer a chapter: a start of the story with its own party, levels, place, story flags, money and items. A
chapter does not run new engine code. It is a save slot that the pack synthesizes, which the chapter session loads as the
game's own Continue does, with no title screen. This page covers the chapters file, what a chapter's slot holds, the chapter
session with its own saves, and the unlock.

## The manifest

```toml
[[chapters]]
file = "chapters.toml"
```

A pack may name several chapters files. The chapters of all the packs of a set are one list, and each id is unique in it.

## The chapters file

A chapters file holds one `[[chapter]]` table per chapter. The numbers are decimal.

```toml
[[chapter]]
id = "androids"                 # 1 to 32 of a-z, 0-9 and _
name = "The Androids"           # the name the title shows
description = "Goku's family."  # a few lines the details window shows (optional)
needs_completed = true          # waits for the game to be completed (see "The unlock")
map = 64                        # 0 to 47 (an original map) or 64 to 127 (a pack map of the set)
leader = [1024, 768]            # the leader's position, in pixels of the map
follower = [896, 648]           # the camera's spot: 128 left of and 120 above the leader
party = [{ character = 0 }, { character = 1, level = 20 }]
roster = [3]                    # characters with a record in the slot who are not in the party yet
flags = [3, 29]                 # story flags set at the start
flagx = [1]                     # extended flags set at the start
items = [{ object = 5, count = 3 }]
zeni = 200
level_floor = 60                # the lowest level taken from a save
join_below = 3                  # a `join` brings the fighter at least that near the party's highest level
```

| Field | Required | Meaning |
|---|---|---|
| `id` | yes | the chapter's id, unique in the set: its save folder is named by it |
| `name` | yes | the name the title shows; not empty |
| `description` | no, empty | a few lines the Data packs screen shows in the chapter's details |
| `needs_completed` | no, `false` | the chapter waits for the game to be completed |
| `needs_chapter` | no | the id of another chapter of the set: this one waits until that one is completed |
| `map` | yes | the map the chapter starts on: `0` to `47`, or a pack map of the set (`64` to `127`); the town screens `48` to `63` are refused |
| `leader`, `follower` | yes | two numbers each, `0` to `65535`: the leader's position and the camera's spot, in pixels of the map. The follower is 128 left of and 120 above the leader (not under 0), as the map's `start` is on a pack map: the game draws the first screen from it, and one that does not fit is refused |
| `party` | yes | one to nine members, the leader first; each character (`0` to `11`) once; an optional `level` from `1` to `100`, the level of a new start (see "Where the levels come from") |
| `join_below` | no | `0` to `99`: the level a scene's `join` brings a fighter to (see "The level a fighter joins at"); without it the fighter comes as its record is |
| `level_floor` | no, `48` | `1` to `100`: the level of a member without a `level` on a new start, and the lowest one a member keeps from a saved game (see "Where the levels come from") |
| `roster` | no | characters (`0` to `11`), each once and none of the party's, whose records the slot holds although they are not in the party: a scene's `join` brings them in |
| `flags` | no | story flags `0` to `127` set at the start |
| `flagx` | no | extended flags `0` to `2047` set at the start |
| `items` | no | entries of the item list: an `object` (`0` to `255`; a new object of the set too, `tables.md`, "Objects") and a `count` (`1` to `24`) of entries of it; at most 24 entries in all. An object from `40` up that no pack of the set gives the chapter refuses the set |
| `zeni` | no, `0` | the money, `0` to `999` |
| `wide_bp` | no, `false` | the chapter's fighters can pass 24 bits of BP (a Super Saiyan's boost): the start has the wide-BP block live, in the Enhanced game, so that no BP is clamped at 16,777,215 |
| `cast` | no | `[[chapter.cast]]` tables: who a character slot is in this chapter (see "The cast") |

A key that is not in this table is refused, so a misspelt key is never a silent default. A `level` the chapter gives must be
one the set has for the character: any other is refused when the chapter is built, and so is a character whose stats come from
a unit row, given a level other than the unit's.

## Where the levels come from

A chapter that has no save yet asks where the party's levels come from: **New start** or **From a saved game**. "Which saved
game?" then lists the three slots of the main story's save and, after them, the **save of each chapter** of the packs that
are on in the list and has one: the chapter's name, with "- end" once the chapter is completed, and its leader's level (a
long name is cut; a long list scrolls). The chapter being started is among them when it has a save ("Start again" can keep
its levels).

The **levels the set has** for a character are those of the image the chapter's packs make:

| The set | The levels |
|---|---|
| nothing about the character | `1` to the end of the game's level table (48; 3 for Dende) |
| a `[[character]]` row (`tables.md`) | `1` to its `cap`, on its rows (past the 100th, by the law of `tables.md`) |
| `free_progression` with a `level_cap` | for Goku to Vegeta, `1` to the cap: the game's rows up to the character's own cap (47 or 48), and past it the curve of the level cap (`free-progression.md`) |
| a character whose stats come from a unit row | the unit's level alone |

- **The floor** is the chapter's `level_floor`, **48** when it gives none. It stops at the highest level the set has for
  the character: a `level_floor = 60` needs a `level_cap` (or `[[character]]` rows) that goes that far.
- **New start.** A member starts at its `level`, else at the floor (or the nearest level the set has).
- **From a saved game.** Each member takes the level, the EXP and the BP the slot has for the character, with its maximum HP
  and KI (full) and the byte `$0E` of its record, the wide levels over 99 of that slot's `ssd.mods` included. The `level` of
  the chapter is not used. A member under the floor, or one who never joined that story, is raised to it, with the set's
  values for that level. A member over the highest level the set has stops there, with the set's values for it: a save made with a level cap,
  played by a set without one, gives 48. The BP's part past 24 bits is kept for a member of the save's party by
  its position, and for one who is not in it in its snapshot's part (`state.md`), as in the game. The party, the place and the flags are the chapter's; for the money and the items see "Money and items from
  a save". The save and its sidecars are only read.
- **From a chapter's save** the same holds, with two differences. The slot is the save's **most advanced** one (a
  chapter's start writes slot 1, the player's Saves any of the three): the one whose party has the highest sum of levels,
  then of EXP, the first of equals. And a member of this chapter's **cast** that the save holds in the same slot under the same `unit` keeps
  its own level, EXP, BP, HP and KI, from the floor to the cast's cap (below the floor: the cast's values for it). A save
  with no game in any slot is refused. What is read is the chapter's **end save** once the chapter is completed (see "The
  end of a chapter"), and what the chapter last **saved** before that, or when a chapter was completed without one.
- **The characters capped below 48.** With a `level_cap`, the main story's curve of Goku, Piccolo and Vegeta (whose own
  cap is 47) goes on from level 47, while their row of level 48 is a form's and far stronger; it is what a new start
  without a level cap gives them. So **in a chapter** their curve of battle power, HP, KI and the byte `$0E` goes on from
  the row of 48: at level `L` each is the row's value times the curve's law from 48 (`free-progression.md`, "The
  extension", with 48 as the anchor). The EXP a level begins at stays the main story's, unless the chapter gives one curve
  ("From level 48 on"). It is the law the chapter's
  enemies follow, so a party of level 48 and one of a higher level get the same kind of fight: at 90 Goku has about
  30 000 000 BP (5 300 000 at 48), where the main story's curve gives 1 600 000. It holds for a new start (at 48, the row
  itself), for the levels from a save (a battle power, maximum HP or maximum KI below the chapter's curve is raised to
  it; a value of the save above it stays) and for the levels gained in the chapter. The other characters' caps are 48 and
  their curve goes on from that row. The main story is not changed.
- **A slot of the cast** (but for one a chapter's save gives, above) starts at the highest level of the rest of the party,
  up to the cast's cap, with the cast's own table. In a party of the cast alone it starts at its `level` (the floor without
  one, and from a saved game).
  Porunga's cards and level wish raise a slot of the cast up to the cast's cap. A slot with a cap up to 100 in a chapter
  without one EXP curve is given a level and its EXP, as the original gives below its own cap; the others get the level's
  BP, HP and KI too, from the original's cap up.

What a record cannot hold (a level over 99, EXP and BP past 24 bits) goes to the chapter's `ssd.mods`, as the game's own
saves keep it: the high part of a party member's BP by its place in the party, and of a `roster` member's as its
character's snapshot (`state.md`), which a scene's `join` gives its slot. A level's BP carries past 24 bits into the high
part for every member. A chapter's save made without these parts is read as before.

## From level 48 on

A chapter's party starts at level 48, and a chapter can give it level rules of its own from there, as keys of its
`free_progression` (`features.md`) with the chapter's scope:

```toml
[[feature]]
name = "free_progression"
chapters = ["trunks", "androids", "cell"]
ginyu_arrival = 3
level_cap = 999
exp_at_48 = 400000              # one EXP curve for every member
gohan_bp_percent = 250          # a share of battle power, one character at a time
krillin_bp_percent = 250
tien_bp_percent = 250
yamcha_bp_percent = 250
chiaotzu_bp_percent = 250
```

- **One EXP curve.** Level `L`, from 48 up, begins at `exp_at_48 * ((L + 5) / 53)^2`, rounded, for every member, the cast
  included: the same EXP is the same level. With 400 000, level 60 begins at 601 638, 72 at 844 286 and 100 at 1 569 954.
  Below 48 the rows are the game's or the cast's.
- **A share of battle power.** The battle power of a character with a percentage is its row of 48 (all the levels up to
  it) times the percentage, and from there the law of the chapter's curve. HP and KI are not changed. Goku, Piccolo (and
  the unit he fuses into), Vegeta and the cast have no percentage.
- **Where they hold.** A new start, a start from a saved game (a battle power under the curve is raised to it), a `join`,
  the level-up after a fight, a trial's levels, Porunga's card and level wish. Continuing a chapter's save raises nothing:
  its battle power is the save's, and the levels gained from then on bring the curve's.
- **Several levels at once.** The level-up check after a fight gives every level the EXP has reached, up to the cap. A
  member saved with the EXP of a steeper curve gets them in one fight: a Trunks of level 100 with 3 899 610 EXP is at 160
  after it.
- **No pay for an empty enemy slot.** A move of the game can stand a member of the party in the fifth enemy slot; knocked
  out there with no enemy in that slot since the battle began, the original pays about 1.5 million EXP (the reward of a
  unit that does not exist), unseen under a cap of 48. With these rules that knock-out pays nothing, as in any session whose
  level cap is raised (`free-progression.md`, "Rewards").

The six keys go together (`100` for a character that gets no more). Without them every character keeps its own EXP and
battle power, as in the main story.

## Money and items from a save

**From a saved game** (the main story's slot or a chapter's save) the start has:

- the save's money **plus** the chapter's `zeni`, at most 999;
- the chapter's `items`, then the save's: the units of its Enhanced bag (`ssd.bag`) when it has one for that slot (for a
  completed chapter `end.bag`), else the entries of its item list. The chapter's own come first, so they always have
  room; the save's follow as far as the bag takes them (60 stacks of 99 units). The new slot gets its bag with them.

The story's own objects stay behind: those with the story bit (AID) or that cannot be dropped, the Dragon Balls, and the
objects the story hands out itself. Of the original's: **20, 23, 24, 26, 27, 31 and 32 to 39**. Of the story pack:
**43** (Medicine), **44** (Remote), **46** (Cape) and **47**. An object the chapter's set does not know stays behind too. A
chapter completed before `end.bag` existed brings one unit of each entry of its list.

A **new start** has the chapter's `zeni` and `items` alone.

## The level a fighter joins at

In a chapter with `join_below = n`, a fighter a pack scene's `join` brings into the party (a newcomer, or one who comes
back) is raised to the highest level among the other members **minus `n`**, never below the chapter's `level_floor` and
never below its own level, up to its cap. It gets the BP, HP, KI and EXP of the levels it gains, on its own rows (the
cast's or a `[[character]]`'s, else the game's and the level cap's curve), and comes with HP and KI full. A fighter
whose stats come from a unit row stays as it is. A `battle.with` that borrows a fighter changes nothing.

## The cast

The game has twelve character slots. A chapter that needs a character the game does not have gives it the slot of one it
does not use, for that chapter only: the chapter's **cast**, one `[[chapter.cast]]` table for each slot it changes, after
the chapter's own keys.

```toml
[[chapter.cast]]
slot = 9                        # the character slot, 0 to 11
name = "Trunks"                 # the slot's name in this chapter
face = 107                      # the face index that portrays it
unit = 107                      # its unit id: stats, commands and battle picture
cap = 100                       # its level cap

[chapter.cast.curve]            # its level table
hp = { a = 80, b = 12, c = 1.0 }
ki = { a = 4, b = 0, c = 1.0 }
bp = { a = 0, b = 100, c = 1.2 }
exp = { a = -10, b = 10, c = 2.0 }
```

| Field | Required | Meaning |
|---|---|---|
| `slot` | yes | the character id, `0` to `11`; each once in a cast |
| `name` | yes | plain text of the game's font, 1 to 15 tiles |
| `face` | yes | `0` to `255`: the face drawn for the slot (a `[[face]]` of the chapter, or an original face) |
| `unit` | yes | `0` to `127`, not `74` (the story's temporary record, which earns no EXP); each once in a cast. A fighter's portrait in a battle keeps only 7 bits of the unit id (`1D:85D1`), so a unit from `128` up would show another face. It is the unit id of the slot's record: its commands, its class and defence factor and, by the unit's `sprite_like`, its battle picture (`tables.md`) |
| `cap` | yes | the level cap, `1` to `999`; a party member of the slot cannot start over it. Past 100 the table has no rows: the values go on by its law (`tables.md`, "Characters: levels and caps") and the record's level byte stops at 99 (`state.md`, "Wide levels") |
| `curve` or `row` | yes | the level table, in the forms of a `[[character]]` (`tables.md`, "Characters: levels and caps"): `[chapter.cast.curve]` with optional `[[chapter.cast.row_override]]`, or 100 `[[chapter.cast.row]]` |

The rules the pack is checked for:

- The cast's levels are the only levels of the slot in its chapter: a `[[character]]` row for the same id that applies in
  that chapter (without a scope, or scoped to it) is refused.
- A `unit` from `105` up needs its `[[unit]]` row in the chapter, and a `face` from `105` up its `[[face]]`: the game's
  tables have 105 rows of each. The entries may be global or scoped to the chapter.

In a session of the chapter:

- The slot's name is the cast's, wherever the game writes the name of a character from its string table, and in the HD
  menus (a translation of the text does not rename a cast slot).
- The record the game builds for the slot, and the one the chapter starts from, has the cast's unit id and the stats of
  the cast's rows. The slots 8 to 10 are not given the stats of a unit row, as the original gives them, and slot 11 is not
  held to Dende's three levels.
- The slot gains levels after a fight like any character, also in the slots 8 to 10, which the original leaves out, up to
  the cast's cap, which is its own whatever `free_progression` says. It counts in the party's level the enemies follow
  (`enemy_scaling`).
- The portrait the game draws for the face index `unit` (the party's corner portraits go by the record's unit id, and a
  message's `{portrait N}` with the same number) is the face `face`. In a battle (its command window and its actions),
  and for a message's portrait, a `[[face]]` of the set at the id `unit` itself is shown instead (`art.md`, "Faces"), so a
  fighter may look different in battle than in the menus.
- The party's portraits of the game's own screens (the field menu's corners, the status pages, a battle's windows) are
  drawn in their face's colours. The game takes their palette row by the character slot, and gives the slots 2 and 8 to
  12 the green row of the Namekians: a member whose face is the pack's is drawn in the row its tiles are derived in, and a
  cast slot with an original face in that face's row.
- The HD menus show the cast's name, face, class (of the chapter's `[[unit]]` row, else of the original unit) and levels.

Outside a session of the chapter (the main story, any other chapter) nothing of the cast is in the game. A cast needs no
`chapters` scope: it is the chapter's own. What the cast does not change: slot 7 keeps the game's lowest level of 17, and
what the story's routines do to a slot by its number (slot 0's Super Saiyan, for one) they still do.

### The registry

A new character keeps **the same slot in every chapter**, so that a later version can carry its levels from one chapter to
the next. A new chapter takes its characters from this table and adds to it.

| Slot | Original | In the chapters |
|---|---|---|
| 0 | Goku | Goku |
| 1 | Gohan | Gohan |
| 2 to 7 | Piccolo to Vegeta | as in the original |
| 8 | Nail | **Android 16** (`cell`) |
| 9 | Tsumuri | **Trunks** |
| 10 | Maima | free (reserved: Goten) |
| 11 | Dende | free |

A new look of the same character (clothes, an older Gohan) is art, not a cast change.

### Guests

A character of the cast who is not a member yet (Android 16 in `cell`) can still play: list him in the chapter's `roster`,
so that the slot holds his record from the start. A scene then gives him to the player as the party of the moment
(`party.set`, `scenes.md`, "The party of the moment"), where he comes at the level a `join` would bring him to, or lists
him among the fighters of a `battle.with`, where he fights with his record as it is. What he gains stays in his record,
for when he joins. A fighter who never joins (a champion for one fight) is no cast slot: he is a unit of the pack, given
to one battle by `battle.guest` (`scenes.md`, "Guests"), with the level and the stats of the unit's row, and he gains
nothing.

## Props on the map: `[[map_prop]]`

A chapter's story places are best seen before the party reaches them: the player can choose to gain levels first. A
**prop** is a picture the Enhanced picture draws on a pack map's HD art at a place, while its flags hold: a landed ship,
the enemies who wait for the party.

```toml
[[map_prop]]
map = 64
at = [2040, 1138]               # where the middle of the picture's bottom edge stands, in map pixels
file = "art/hd/props/captain.png"
when = ["not flagx 2"]          # gone once the battle is won; without `when`, always shown
```

| Field | Required | Meaning |
|---|---|---|
| `map` | yes | a pack map of the same pack that has a `[[map_art]]` |
| `at` | yes | two numbers, inside the map: the middle of the picture's bottom edge (a figure's feet) |
| `file` | yes | a PNG or WebP at 4 x the game's size, transparent around the figure; each side a multiple of 4, up to 2048 |
| `when` | no | the conditions, all of which must hold, in the syntax of a trigger's (`triggers.md`), flags only: `flag N` or `flagx N`, each with an optional `not` |
| `chapters` | no | the chapters the entry is limited to (`tables.md`, "The chapter scope") |

- A figure that is still on the screen when a battle starts is best a prop. The game turns to its battle state while
  the map is still fading out, and from that frame a map object is drawn as a fighter: it can show another unit's battle
  art, or a field pose that has no variant. A prop fades with the map.
- A prop is part of the map's layer: the party and the map's objects are drawn over it, and the fades and a menu's
  darkening apply to it as to the map. It appears and goes on the frame its flags change, a scene's included. Props that
  overlap are drawn in the order of the pack. A map has at most 64.
- It is a picture only: it blocks nothing and starts nothing. The story starts from a trigger (`triggers.md`) whose
  rectangle is where the party **walks into** the figure: tight around it, so that nothing starts before the player has
  seen it, and across the whole path where the party must not walk past it.
- A battle or a scene that a trigger starts does not redraw a prop: set its flag where the figure should leave.
- The Classic picture, and an Enhanced picture without the HD art, do not draw props.
- `mod-check` refuses a prop whose map is not the pack's or has no HD art, whose place is outside the map, whose picture
  is missing or of another size, and a condition that is not a flag.

A prop can also be a thing to find. A **pickup** is a prop, a small trigger over it and a scene that gives the object once: the
prop (`when = ["not flagx 120"]`) is a capsule lying on the ground, the `[[trigger]]` has the same condition and a rectangle a
little larger than the picture, and the scene says what was found, gives the object and sets the flag (`scenes.md`):

```
scene capsule_1:
    text 710
    item.give 40
    flagx.set 120
    end
```

The prop goes the moment the flag is set, and the trigger stops holding with it, so the capsule is found once and a saved game
keeps it so. The island city of "The Androids" has five (`examples/story-trunks/triggers.toml`).

## What the slot holds

The chapter's slot is slot 1 of its save. The game's builder makes the party's records, as it does for the same party in
`xtask save-edit`: each member's record at its level, with its battle power, HP and KI, and its EXP. A member of a cast
slot gets its record from the cast in the same way: the unit, and the sums of the cast's rows up to its level. The party list and its size
are set, and so are the leader's and the follower's positions and the map. A character of the `roster` gets a record
too, at the level a member would have (the new start's, or the save's with its floor; a cast slot takes the highest level
of the party's other members), marked as not in use until a scene's `join`. The BP's part past 24 bits is kept by party
position, so a character who is not in the party has at most the record's 24 bits. The story flags, the money and the items are set as
the table gives them. The byte the map's set-up gives for the countdown is set too (`$01E4`): for a pack map it is `0`.

The extended flags do not fit in the save, nor do a level, an EXP or a BP past the record's fields. They go to the sidecar
`ssd.mods` beside the slot, in the same form the game's mod state uses, keyed by the slot's checksum
(`ssd_mod::chapter::Synthesized::sidecar`). A chapter with none of them has no sidecar.

The slot does not carry what the game keeps outside its save: the names the dialogue fills in, the scene in progress and the
story-transition state (`docs/re/data/title-chapters.md`, section 12). The map's own triggers start a scene when the flags and the position say so.

## The chapter session

A chapter starts from the Data packs screen (Y on the title; also Options, Gameplay, Data packs, and the Android touch
MENU). A on an open chapter without a save asks "Start
this chapter?": **New start**, **From a saved game** (then "Which saved game?", "Where the levels come from"; an empty one
cannot be chosen) or Cancel. A chapter with a save asks "Continue this chapter?": **Continue**, **Start again** or Cancel.
Either start, and Continue, restarts the game straight into the chapter (see "Past the title"). The chapters listed are those of the packs that are on in the list. When the
list is not the set in use, the chapter's start applies it first, in the same restart. The command line does the same, in an Enhanced run:

    ssd-recompiled --mode enhanced --chapter androids
    ssd-recompiled --mode enhanced --chapter androids --chapter-from 2

`--chapter-from` is "From a saved game": a slot of the main save (`1` to `3`) or a chapter's id, for that chapter's save
(`--chapter-from trunks`, read from `saves/chapters/trunks/`). A chapter that has a save continues it and takes nothing from
either.

It takes the set `mods\mods.toml` enables, or the packs given with `--mods`. An unknown id, or a set that is not used, is an
error that names the reason: a chapter that cannot start ends the run, and a windowed run says why in a message box. On Android a chapter starts from the same screen; the app starts the game again in the same
process, with the chapter for that run. Inside a chapter session, Restart, Change language and the setup pages start the same
chapter again, on its own save (a setup that changes the mode to Classic leaves it: a chapter is Enhanced). Only "Main game"
(or applying another set of packs) leaves the chapter.

The chapter's save and its sidecars live in their own folder under the saves folder, `saves/chapters/<id>/`, and the main
saves are never touched. A folder with a battery save already continues it. Only a run that persists writes the files (a
windowed run does); any other run starts the chapter from the fresh slot in memory and writes nothing. The options kept per
save slot (`ssd.options`) and the save states (`states/`, and the state Android keeps in the background) are the chapter's
own, in the same folder: a state holds the battery save, so a state of a chapter can never be loaded in the main game, nor one
of the main game in a chapter. A chapter that waits
is listed grey and says "locked" until the unlock below; the command line does not check it.

A completed chapter (see "The end of a chapter") has a tick in the list. With a save, A on it asks "Chapter completed",
with the same three choices. Start again, completed or not, asks "Start again?" ("The chapter's save will be replaced."), then
where the levels come from, as a first start does. The command line's form is `--chapter-again`, which replaces the
chapter's save, if it has one, with a fresh start; it holds for that one start, and no restart repeats it. The new start
replaces the battery save and removes what belongs to it: `ssd.mods`, the bags (`ssd.bag`) and the state Android keeps in
the background (with `background.hd` beside it). The chapter's completion, its options and cheats per save slot and the player's save states stay.

### Past the title

A chapter session shows no title: its GAME START would start the main story, and the game's Save, whose first slot is
slot 1, would then write over the chapter. The game goes from the power-on into the chapter's save, with no button
pressed:

| The chapter's battery save holds | What the session does |
|---|---|
| one saved game (every fresh start) | loads it, as Continue, the slot and "Yes" do: the chapter's start, or the saved spot |
| two or three (the player saved in another slot) | shows the game's "Which slot?" list; the chosen one is loaded as in the game |
| none (a damaged save the boot cleared) | the game's own title, as the original |

Every way back to the title goes the same way, since each goes through the game's boot: a button on the Game Over screen,
a reset and the end of the chapter all lead back into the chapter's save. Only "Main game" leaves the chapter. The main
story's title is the original's. The engine does this in an image built for a chapter's session
(`ssd_game::mods::chapter`, the wrapper of `00:9D97`); a pack gives nothing for it. A save state, or the state Android keeps
in the background, goes on from where it was made.

A save that holds another game (a New Game saved into a chapter's folder by a version that showed the title) is a saved game
like any other: "Start again" replaces it with the chapter's start.

## When a pack is updated

A player keeps saves and states across the versions of a pack. Nothing in them names the version; what the game checks
is the data itself, so there is **no number a pack author must bump** for it. (Give each released change a new
`version` all the same: it is how the player and the Data packs screen tell two releases apart.)

- **Save states** (a slot of `states/`, and the state Android keeps in the background) hold the whole machine, which is
  only right on the data it was made with. A state is keyed on the CRC32 of the game's image with the packs in it. A
  change of anything that goes into the image (a map, a trigger, a scene, a text, a table, a cast, a feature) makes the
  states of before refuse to load; a change of the version, the HD art or the props alone does not. A refused slot
  leaves the game as it is and says "Not loaded: this state is from another version of the data packs." A refused
  background state is dropped, the game starts from the battery save, and says "The data packs were updated: the game
  goes on from your save."
- **The battery save** holds the story: records, items, money, flags and the party's place, and it goes on with any
  version. The place is the one part a new map can break, so a chapter's Continue checks it in each of the three slots
  (`ssd_mod::home`). On a pack map, the leader must stand where the party can walk to from the start of the map (the
  chapter's `leader` on the chapter's map; on another pack map, 128 right and 120 below the map's `start`), through the
  walk attributes of the metatiles. A party that does not (outside the map, in a wall, on ground no path reaches, or on
  a pack map the set no longer has) is put on the chapter's `map`, `leader` and `follower`. Everything else in the slot
  stays, and the entries of the sidecar files follow the slot's new checksum word; the background state, which is of
  the game before, is removed. The game says "The chapter was updated. The party is back at its start." A place that
  can still be walked from is kept. A save on an original map is never moved.

What a pack author must keep:

- The pack's `id`. An installed pack is the file `<id>.ssdpack`, and the set of enabled packs names it by that id: a new
  id installs a second pack beside the old one, with the same chapters, and the two cannot be on together. The pack's
  `name` may change. A chapter's saves go by the chapter's own id, which must stay too. (`examples/story-trunks` has the
  id of its first chapter, `story.trunks`, under the name "Story Chapters".)
- The chapter's `leader` on open ground: it is where a stranded party comes back to. With a `leader` that is not on
  open ground nothing is checked.
- A way from the `leader` to every place a player can have saved at. A place cut off from it (an area only a scene's
  `gomap` reaches, say, on the chapter's own map) counts as stranded. Put such an area on a pack map of its own, with
  its `start` in it.
- A story that goes on from the start with any set of its flags: the party comes back to the start with its progress,
  and walks from there.
- The meaning of the extended flags and of the pack map ids: a saved flag keeps its number.

## The end of a chapter

A scene ends a chapter with `chapter.end` (`docs/re/data/scenes.md`, "The extension commands of the packs"). The game
writes a marker in the mod state block, the driver reports it once as an application event, and the app writes the chapter's
**end save** and the file `saves/chapters/<id>/completed`, one line with the date of the first completion (`YYYY-MM-DD`, UTC),
then the game goes to
the boot, which in a chapter session leads back into the chapter's save ("Past the title"). Once the game is back on the
field, a note says for a few seconds that the chapter is completed and how to leave it (Data packs, then Main game). The
chapter's own save stays as its last save left it.

**`chapter.complete`** records the end in the same way (the end save, the `completed` file) and does not go to the boot:
the scene goes on to its `end` and the party stays on the field, with every flag of the story. A chapter that ends so should
open the ways back across its maps once it is finished (triggers and doors `when` the last flag), and keep its story
triggers off by their flags. The note says to explore and save: the chapter's own save has the finished story only once
the player saves.
The chapters of `examples/story-trunks` end so: the first one's last scene (152, on the crater) sets flag 69, which
opens the way west back to the wasteland (`triggers-trunks-crater.toml`).

The **end save** is the party as it stands when the scene ends, made as the game's save routine makes a slot (the party's
records, items, money and place, with the mod state: wide levels and BP, extended flags), kept in `saves/chapters/<id>/end.sav`
and `end.mods` as slot 1 of a battery save. It is apart from the player's own saves of the chapter (`ssd.sav`, whatever slots
the player used), which a completion never touches; the next completion replaces it. "From a saved game" reads it for a completed
chapter, which the list marks "- end": the levels of the end of the chapter, however the player saved on the way. A chapter
completed before end saves existed has none, and its list line reads its own save. Start again keeps it, as it keeps the
completion. The end of a chapter is not the completion of the game:
the main saves' `completed` is not written. The same scene language has the chapter's other tools: `battle.with` (a
battle of chosen characters: they enter with full HP and KI and keep what it gives them, and the party is put back
after it) and `item.give` (a gift for the item list).
A chapter's fresh start deals the party a hand of five cards, two of them Hitsu (the card that opens a fighter's list of
moves). `fly.to x, y` flies the party over the map to a story place, with the original's own flight (`docs/re/data/scenes.md`,
"The map flight").
A chapter's story battles cannot be fled: no enemy runs away from a battle a pack's scene starts, unless the scene starts
it with `battle.fleeable`. A `join` in a pack's scene also lists the member in the party's list.

## The unlock

A chapter with `needs_completed = true` is offered once the game was completed. The completion is recorded by the endings of the
game: the two mode inits that run once per ending write a marker in the mod state block; the driver reports it once as an
application event; the app writes the file `completed` in the saves folder, one line with the date of the first completion
(`YYYY-MM-DD`, UTC). The endings are recorded in Enhanced runs only.

A chapter with `needs_chapter = "<id>"` is offered once that chapter's own `completed` file exists (see "The end of a
chapter"); the list says "Locked: finish <name> first." until then. It may have `needs_completed` too: then it waits for
both. The id must be another chapter that a pack of the set offers.

The unlock rule is `ssd_mod::chapter::unlocked`: a chapter is offered when everything it waits for is done, or a cheat
unlocks it. The cheat is the Cheats screen's row Unlock chapters (Story, Off or On), kept with the save's cheats like
the other rows.

## The tool

    cargo run --release -p xtask -- chapter-save <pack>... --chapter <id> --out <folder> [--from <main.sav> [--slot N]]

writes the slot a chapter starts from, as `<folder>/ssd.sav` and, when it needs one, `<folder>/ssd.mods`: a new start, or
with `--from` one with the levels of slot `N` (1 to 3, default 1) of that save, whose `.mods` file beside it is read too. It is
the same synthesis as the chapter session, and it refuses to overwrite a file. `save-dump <folder>/ssd.sav` reads the result back.
