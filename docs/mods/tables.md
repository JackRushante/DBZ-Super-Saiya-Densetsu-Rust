# Data tables in data packs

A data pack can add or replace the game's tables of fighting data: the units (enemies and the other fighters) with
their stats, names and command lists; the attacks; the encounter groups; the characters' levels, with their caps; and
new objects (items).
It does this with one file, `tables.toml`, that the pack's manifest names. The game does not change: each row is
checked when the pack loads and laid out in the bytes the game already reads, so a battle, a level-up and a status
line use the pack's numbers exactly as they use the original's.

## The manifest

```toml
[[tables]]
file = "tables.toml"
```

A pack may name several tables files. A row given twice, in one file or in two files of the pack, is refused.

## Ids

Each table is numbered. An id inside the original range replaces that original row; an id past it adds a new one.

| Table | Original ids | Replaces | New ids |
|---|---|---|---|
| `[[unit]]` | 0 to 104 | the unit's stats, name and command list | 105 to 254 |
| `[[attack]]` | 0 to 68 | the attack's name, KI cost and animation | 69 to 254 |
| `[[group]]` | 0 to 111 | the encounter group | 112 to 254 |
| `[[character]]` | 0 to 11 | the character's levels and cap | (none) |
| `[[object]]` | 0 to 39 | (none: an original object is not replaced) | 40 to 127 |

A new unit needs a `sprite_like` and a command list. A replaced unit keeps its command list and its sprite unless the
file gives them.

## Units

```toml
[[unit]]
id = 105
name = "Guard"
class = 1          # 0 to 6
level = 5          # 0 to 255
hp = 300           # 0 to 65535
bp = 1000          # 0 to 16777215
ki = 50            # 0 to 65535
defence = 30       # 0 to 255, the defence factor of the damage formula
tie = 7            # 0 to 255, the tie-break when two fighters act at the same time
exp = 0            # the EXP the unit gives when it is beaten, 0 to 16777215
sprite_like = 4    # an original unit (0 to 104) whose battle picture the unit uses

[[unit.command]]   # the command list, slot 0 first
id = 0             # a command id, 0 to 255 (255 is a blank line)
attr = 16          # 0 to 255, the animation number of the move
factor = 4         # 0 to 255, the attack factor of the move (255 is none)
```

To replace only the command list of an original unit (0 to 104), give `commands_only = true` and the list. The stats, the
name and the sprite stay the original's: a stat, a name or a `sprite_like` next to it is refused, and a new unit (105 and
up) cannot be given this way.

```toml
[[unit]]
id = 59
commands_only = true

[[unit.command]]
id = 0
attr = 16
factor = 8
```

To add moves after an original unit's own list, give `commands_append = true` and only the new slots: the game reads the
unit's list from your ROM when the pack is loaded and adds them at the end, so the pack holds nothing of the original. The
two keys cannot be given together.

```toml
[[unit]]
id = 59
commands_append = true

[[unit.command]]
id = 0x33
attr = 0xFF
factor = 255
```

The name is plain text of one to fifteen tiles: letters, digits, a space and `! ? . , ' -`, the ellipsis and the quote
marks. A name with a `{...}` slot is refused.

A new unit borrows its battle picture from `sprite_like`: the pose set of the original unit is used, and the unit's own
row gives its stats. The picture is borrowed on both sides of a battle: an enemy, and a party member whose unit is this
one (a chapter's cast, `chapters.md`). The command list of a unit is what the battle menu and the counter-attacks of the enemy read.
The HD Status screen lists a member's techniques from the same lists and attack rows, the pack's among them.

What else the game keeps by unit id has the original's units only. A unit that borrows a sprite is looked up as its
`sprite_like` in the tables that choose a fighter's animations, and shows that unit's face when the set gives it none of
its own (in a battle too: `art.md`, "Faces"). Special behaviour that the game ties to the borrowed unit's animations comes with them. As an enemy, a new unit
(105 and up) uses the moves of its command list in turn, slot 0 first, the blank lines left out, and a card gives it no
special move.

## Attacks

```toml
[[attack]]
id = 69
name = "Guard Blow"
ki = 10                 # the KI cost, 0 to 255
animation_like = 0      # an original attack (0 to 64) whose effect and animation the attack uses
```

`animation_like` borrows the effect and animation of an original attack: an attack that uses an effect of the
original (for example the Kaioken's) plays it: the effect, the script of the action and the command's flags are the
borrowed attack's; `0` acts as the plain attack does. The KI cost and the name are the attack's own, in the menus and in
the battle's messages. The originals 65 to 68 cannot be borrowed from: the game's table of effects has entries for 0
to 64 only, and a pack that names a later one is refused. Attack `0` (the plain
attack) shows the name of attack `$44`, as the original does: to rename the plain attack, give a name to `68`.

## Encounter groups

```toml
[[group]]
id = 112
units = [105, 105]     # 1 to 5 unit ids, in order
```

The units are placed where the game puts a group of their number: one enemy in slot 0; two in slots 1 and 2; three in
slots 0, 3 and 4; four in slots 1 to 4; five in all. The other slots are empty. A group is used by a battle the scripts
start by its number, or picked by a random encounter of a map that names it. A new group (112 and up) drops no item:
the game's table of drops has the original groups only (a scene gives an item with `item.give`).

## Characters: levels and caps

```toml
[[character]]
id = 0           # 0 to 11
cap = 100        # the level cap, 1 to 100

[character.curve]
hp = { a = 80, b = 12, c = 1.0 }     # the max HP at level L: a + b * L^c
ki = { a = 4, b = 0, c = 1.0 }       # the KI the level adds
bp = { a = 0, b = 100, c = 1.2 }     # the BP the level adds
exp = { a = -10, b = 10, c = 2.0 }   # the EXP at which level L begins
tie = 0                              # the tie-break byte, the same for every level

[[character.row_override]]           # optional: a level whose values change
level = 48
hp = 900
```

Each value is `a + b * L^c` for each level `L` from 1 to 100, rounded to the nearest whole number (halves away from
zero). The packer refuses a formula that gives a value outside its field (`hp` and `ki` 0 to 65535, `bp` and `exp`
0 to 16777215) at any level, and a curve whose level 1 has an EXP other than 0: level 1 begins at 0 EXP.

Instead of a curve, a character may give its rows one by one: exactly 100 `[[character.row]]` tables, level 1 first,
each with `bp`, `exp`, `hp`, `ki` and `tie`, with the same ranges and the same level 1 rule. A `[character.curve]` and
rows cannot be given together, and `row_override` goes with the curve only.

The BP and the KI of a level are added to the character's BP and KI when the level is reached; the HP is the maximum
for the level; the EXP is the threshold of the level. A character with a cap below 100 never reads the rows above it.

A chapter may give a character slot other levels, with a name, a unit and a face, for that chapter alone
(`chapters.md`, "The cast"). A `[[character]]` row that applies in that chapter for the same id is refused.

## Objects

```toml
[[object]]
id = 40                        # 40 to 127
name = "Senzu"                 # as a unit's name: plain text of one to fifteen tiles
attributes = 0xC8              # the attribute byte of the item list, below
price = 50                     # 0 to 254; left out, the object has no price
help = ["Restores all HP"]     # one to three lines of one to sixteen cells, plain text
portrait = "art/hd/senzu.png"  # the HD picture, 128 x 128, a file of the pack
effect_like = 0                # an original object, 0 to 32 but 15; or `effect` in its place, below
```

An object is a new entry of the item list. It reaches the list as any other does: a chapter's start items
(`chapters.md`) may name it.

**Effect.** The object does what the original object `effect_like` does: the same routine, with the same numbers, and the
same steps of the Item screen around it (the choice of a member or of a card, a refusal, the whole-party heal). Wherever
the game acts by the id of the object in use, it is given the model's; the object keeps its own id in the list, with its
own name, price, help and picture, and the use takes its own entry from the list. An effect reads nothing of the new
object, so it cannot be stronger or weaker than its model. Object 15 (Porunga) is refused as a model: its effect keeps
the wishes it has left with its entry of the list (`item_extra`), and the entry of a new object does not get them.

**Defence.** In place of `effect_like`, a row may give an effect of the engine's own:

```toml
attributes = 0x88              # 0x88, or 0x8C for an object that cannot be dropped
effect = "defence"
amount = 20                    # 1 to 255
```

A use raises the defence factor of the party member the player picks by `amount`, up to 255 (the factor of the damage
formula, `defence` in `[[unit]]`: the higher it is, the less damage the member takes). It is **for the battle only**: it
is used from a battle's item list, and the raise holds until the next battle starts, when the game gives every member
its unit's factor again. It cannot be used on the map, where the raise would be lost before it did anything. Uses add
up. The picking of the member and the end of the use are those of object 5 (the battle power boost), without its mark on
the member and its limit of one boost a member. A row has `effect_like` or `effect`, not both, and `amount` only with
`effect`.

**Attributes.** The byte's bits are the game's (`docs/re/data/menus.md`, "The attribute byte"): 7 usable in a battle, 6
usable on the map, 5 a story object (never usable from the menu), 4 asks for a card, 3 asks for a party member, 2 cannot
be dropped, 1 the variant of 3 and 4. Bit 0 is the game's and is refused. Bits 1, 3 and 4 say what a use asks for, so
they must be the model's; bits 7 and 6 may be set only where the model has them (an object may be usable in fewer places
than its model, not in more).

**Picture.** The game's own picture is derived from the HD one as a face's is (`art.md`), in a palette of up to fifteen
colours chosen from the picture. The Enhanced picture and the HD menus draw the HD picture.

**Name.** The game's Item list is a narrow window: keep a name to 8 characters (the original's longest are 7), or it
runs out of the list. The HD Item screen has more room.

**Help.** The help is the one page the Item screen shows.

**Scope.** Every `[[object]]` is a new row, which the main story cannot reach by itself. A tables file limited to
chapters (`chapters = [...]` on its `[[tables]]` entry, `README.md`, "Chapter scope") gives its objects in those
chapters only.

**Limits.** The ids end at 127 because the game finds the name a message writes by doubling the id in one byte. The
cheats' item spawner lists the set's new objects after the original ones.

## Where a pack unit's row is read

A unit with a pack row, new or replaced, has its own numbers wherever the game reads a unit's row by its id: the records of a
battle and of the party, the class the battle reads by unit id (the card that matches the class gives the bonus), the defence
factor a routine sets in a party record, and the EXP a defeated enemy adds to the battle's total. The enemy scaling
(`features.md`) starts from the same row.

When the game picks a card for a unit, the weights of the pick come from a second table indexed by the unit id, which has the
original's 105 units only and which a pack row does not give. A new unit (105 and up) takes the weights of its `sprite_like`;
an original unit keeps its own.

## What the tables do not change yet

- the promotion of a character (its level is set to the cap plus one) reads the original cap and the original level rows
  for the values it copies;
- an effect that adds one level to a character stops at 99;
- a fighter's portrait in a battle is chosen by the low 7 bits of its unit id (`1D:85D1`): a unit from `128` up, on
  either side, shows the portrait of the face 128 below it. A cast slot is held to units below 128 (`chapters.md`).

A cheat that multiplies the enemies of a random encounter rebuilds them from the group's units, the pack's for a group a
pack gives.
