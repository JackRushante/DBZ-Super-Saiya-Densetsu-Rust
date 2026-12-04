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
absorbs_ki = false # a ki attack heals the unit instead of hurting it (default false)
endless_ki = false # the unit's KI never runs out (default false)
drop = 44          # an object, 0 to 127, the unit may leave after a won battle (default none)
drop_chance = 30   # its chance in percent, 1 to 100 (default 100)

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

**A name in a battle message.** The battle's window holds 17 cells in a line, and the game breaks the lines of its messages
by hand for its own, shorter names. When a battle message writes the name of a pack's unit (or object or attack) and a
line would pass the window, the game lays the page out again for that message: from the first line that is too long, the
line ends become spaces and a line end goes where the next word would not fit ("Android 19 drained 84 HP from Vegeta!"
is written as "Android 19", "drained 84 HP", "from Vegeta!"). A message without a pack's name, and a message that fits, is
the original's. A name of up to 13 characters fits every battle message. A name of 14 or 15 characters can still pass
the window in five rare messages that stick the name to other characters with no space (the quoted name of a found item,
the quoted name that ends a line, one attack message): keep names to 13 characters if they matter.

A new unit borrows its battle picture from `sprite_like`: the pose set of the original unit is used, and the unit's own
row gives its stats. The picture is borrowed on both sides of a battle: an enemy, and a party member whose unit is this
one (a chapter's cast, `chapters.md`). The command list of a unit is what the battle menu and the counter-attacks of the enemy read.
The HD Status screen lists a member's techniques from the same lists and attack rows, the pack's among them.

What else the game keeps by unit id has the original's units only. A unit that borrows a sprite is looked up as its
`sprite_like` in the tables that choose a fighter's animations, and shows that unit's face when the set gives it none of
its own (in a battle too: `art.md`, "Faces"). Special behaviour that the game ties to the borrowed unit's animations comes with them. As an enemy, a new unit
(105 and up) uses the moves of its command list in turn, slot 0 first, the blank lines left out, and a card gives it no
special move; in a group with `normal_attacks` ("Encounter groups") it uses slot 0 alone.

### The androids' rules: `absorbs_ki` and `endless_ki`

Two optional keys of a `[[unit]]` that gives all its stats (a new unit, or a replaced one). A unit with `commands_only` or
`commands_append` takes neither.

**`absorbs_ki = true`.** A ki attack that hits the unit heals it by the damage it would have done, up to its maximum HP.
At full HP it gains nothing and loses nothing. The heal is shown with the game's own message of a draining move, with the
unit first: "Android drained 300 HP from Gohan!"; the number is the HP the unit gained, 0 at full HP.

- A **ki attack** is a move whose KI cost is above 0: the `ki` of the pack's `[[attack]]`, else the original attack's
  cost. So a pack decides which of its own moves can be absorbed: one with `ki = 0` is a blow.
- The plain attack, a counter-attack, the special attack (which strikes with the plain attack) and the Kaioken are blows:
  they hurt the unit as any other.
- A dodge, a miss or a graze does what it does to any unit: nothing. So does a hit on a side the story protects.
- The heal takes the place of the damage: the unit is not knocked out by that hit, and it does not reach the HP at
  which some story enemies withdraw. The damage cheats do not multiply the heal.
- In a gravity trial of the spaceship, which has its own short list of messages, a heal may show no message.

**`endless_ki = true`.** The unit pays no KI for its moves, and when the game chooses a move for it (an enemy, or a party
member on Auto) no move is too expensive: its KI stays what it started the battle with, whatever the `ki` of its row.
The commands menu of a party member still compares a move's cost with that KI, so give an ally enough `ki` for its most
expensive move.

```toml
[[unit]]
id = 110
name = "Android 19"
# ... the stats, `sprite_like` and the command list ...
absorbs_ki = true
```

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

```toml
[[group]]
id = 113
units = [105, 105]
normal_attacks = true  # the enemies use their plain attack only (default false)
```

**`loot = N`** (1 to 100) gives a won battle of the group an `N` percent chance to leave one object of the loot pool
("The loot pool"), in a free place of the battle's three drops. A gravity trial leaves no loot.

**`normal_attacks = true`** makes the group's enemies use the plain attack, the move of slot 0 of their command list: on
every turn that move, and no special move of a card. Without it a new unit goes through its whole list in turn, which
suits a boss or a story fight. The rule belongs to the group, so one unit can stand in a random battle with its plain
attack and in a story battle with all its moves. It does not change the party's moves (on Auto too). The favourite card
(a card whose symbol is the fighter's class, or 7) works as in the original: it makes the attack hit the whole party,
for the enemies of such a group too.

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

### Battle drops: `drop` and `drop_chance`

Two optional keys of a `[[unit]]` that gives all its stats (a unit with `commands_only` or `commands_append` takes neither).
After a won battle the game gives the party the objects it has picked (up to three), each with its message "Got X!", and
refuses one when the item list is full (24), as it does for its own drops. A unit with `drop = <object id>` may add its object
to that pick: the object is an original one (0 to 39) or one a pack gives (`[[object]]`, 40 to 127), and `drop_chance` is
its chance in percent (100 when left out). `drop_chance` without `drop` is refused.

- Each unit of the battle's group is rolled once, whether it stands or has been beaten; a group of three robots with
  `drop_chance = 30` leaves up to three parts, each at its own roll. A group whose units drop nothing leaves what it left.
- The roll is the game's own random bytes (the same that pick the original's drops), moved by the unit's place in the group,
  so two units do not share a roll. The result follows the game's state, so the same replay drops the same.
- The three places are shared with the original's table for a group of the original game (`$0EA3` below 112): the table's
  drops come first and the pack's take the free places. A new group has no table, so only the pack's units drop. When the
  three places are full the rest is lost.

### Money after battles

With the feature `battle_money` (`features.md`) a won battle pays zeni. It is paid as the original pays its only gift of
money, the story's event: added to the party's money, which stops at 999, with the money multipliers of the difficulty and
the cheats. The victory's message gets a second line: "N XP gained!" then "Got N Zeni!".

The amount follows how hard the enemy team is, a number from 0 to 100:

```text
hardness = 15 * (enemies - 1)                      # 1 to 5 enemies: 0 to 60
         + 3 * (clamp(over, -5, 5) + 5)            # over = the enemies' mean level - the party's level: 0 to 30
         + class * 10 / 6                          # the enemies' mean class, 0 to 6: 0 to 10

random encounter:    zeni = 10 + 140 * hardness / 100        # 10 to 150
any other battle:    zeni = 50 + 150 * hardness / 100        # 50 to 200
```

All divisions drop the remainder. The levels are the ones of the battle's records, so with `enemy_scaling` they are the
scaled ones, and the party's level is the one the scaling reads (the mean of its three highest fighters, at most 99, as an
enemy record holds). For example, with enemies of class 3 three levels under the party, a random battle of one to five
enemies pays 25, 46, 67, 88 and 109; three levels over, a boss pays 93 and a pair of them 116.

A battle that is lost, a story loss included, pays nothing, and neither does a gravity trial, which can be repeated at will.

### The loot pool

The objects a battle can leave and a shop can sell: **every object of the game and of the packs but the story's and the
debug ones**. The one list of the exclusions is `ssd_mod::loot` (`crates/ssd-mod/src/loot.rs`):

- the game's story objects: 15 (Porunga, which keeps its wishes with its entry of the item list), 23 (the radar),
  24 and 32 (the frogs), 26 (Gohan) and 33 to 39 (the Dragon Balls);
- the game's debug objects, which no shop, drop or scene of the original hands out: 27, 30 and 31;
- a pack's story objects: the ones with bit 5 of `attributes` ("Attributes").

That leaves 25 objects of the game and every other pack object. A group's `loot` picks among them with equal chances, and
`mod-check` refuses a unit whose `drop` is outside the pool, and a shop that lists such an object (`shops.md`).

For scale: in the original game, a won random battle leaves an object about 6 times in 10 (the mean over the groups of its
random encounters).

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

**Weighted objects.** An object may weigh on a member while it is in the item list: more EXP from battles and a later place
in the turn order.

```toml
exp_bonus = 50                 # 1 to 255: percent more of a battle's EXP for the carrier
slow = 40                      # 1 to 100: percent less of the carrier's tie-break byte
wearer = 2                     # the character it is for, 0 to 11; left out, every member of the party
```

A row gives `exp_bonus`, `slow` or both; `wearer` goes with one of them. The game has no equipment and its item list is the
whole party's, so "carried" is "in the item list" (the bag's first 24 entries, which are the ones the game reads): there is
no wearing it or taking it off. The object is a keepsake in practice: give it the attributes `0x24` (a story object, which
cannot be used or dropped) and no price.

- **EXP.** Each member of the battle who is a wearer gets the battle's award raised by the sum of the `exp_bonus` of the
  weighted objects that are for them (an award of 400 with +50% is 600). The "N XP gain" message still shows the plain
  award. Two capes add up; the level-up check sees the whole amount, and a chapter's level cap keeps the carry as for any
  award.
- **Speed.** The game picks who acts next by the first two values of the cards in play; a tie goes to the fighter with the higher
  tie-break byte (`tie` in the level rows), and an equal byte to chance. A wearer's byte is lowered by the sum of the `slow`
  of the weighted objects that are for them (a byte of 6 at 40% counts as 3), so the wearer loses more of the ties. Cards
  and damage are not touched: there is no other speed in the game.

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
