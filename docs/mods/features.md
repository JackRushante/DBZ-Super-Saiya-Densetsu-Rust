# Features

A feature is a behaviour the game has by name. A pack selects it in its manifest and gives its parameters; the pack
holds no code, so the behaviour itself is part of the game. A feature the pack does not select is off, and nothing
changes for it.

## The manifest

```toml
[[feature]]
name = "ssj_kaioken"          # the feature's name
max_factor = 10               # its parameters, as the other keys of the table: all are required
hp_cost_percent = 10
```

Each feature is given once per pack. A name the game does not have is refused, and the refusal lists the names it knows.
A parameter is a whole number in a range, or one of the names the feature gives to its values (`difficulty = "hard"`): a
parameter that has names takes only them, and one that has none takes only a number; the unlocks of `super_saiyan_card`
alone take a name or a number. A parameter that is missing, that the
feature does not have, that is of the wrong kind or that is out of its range is refused, and the refusal names the feature
and the parameter.

## Known features

### `vegeta_obeys`

The party's Vegeta carries out every command. The Vegeta who is in the party on Namek (unit 80) sometimes refuses one and
says "I don't want to!". That is a rule of the unit, which no flag of the story turns off, so a chapter whose story has
him fight along switches it off with this feature. Nothing else of his battles changes.

| Parameter | Range | Meaning |
|---|---|---|
| `on` | 0 or 1 | `1` has Vegeta always obey, `0` leaves him the original's refusals. |

```toml
[[feature]]
name = "vegeta_obeys"
on = 1
chapters = ["trunks"]
```

### `battle_money`

A won battle pays zeni, which the original never does. The amount follows the strength of the enemy team: 10 to 150 in a
random encounter, 50 to 200 in any other battle (`tables.md`, "Money after battles", with the formula).

| Parameter | Range | Meaning |
|---|---|---|
| `on` | 0 or 1 | `1` has won battles pay, `0` leaves them as the original's. |

```toml
[[feature]]
name = "battle_money"
on = 1
chapters = ["trunks"]
```

### `super_saiyan_card`

A command with which the player turns a fighter into a Super Saiyan. The original has none: Goku turns by himself in the
last fight of the story, and Super Saiyan Vegeta is only an enemy. The pack puts an attack in the fighter's command list
(`tables.md`, `commands_append`) and names it here. When the fighter's turn comes with that command, **the turn is the
transformation**: the original's own animation of Goku's Super Saiyan (the flashes, the close-up of the hair turning
gold, the aura, "I have become a Super Saiyan!"; the story's other lines are left out, the cry for the party's fallen
friends too, so the turn is the same with members of the party down, and for Vegeta his own pictures are drawn), with
no attack and no damage. When it ends he is the Super Saiyan, with full HP and KI and his battle power
times `bp_percent`. His other commands and his picture are those of the Super Saiyan's unit from then on. The card's own
animation and factor in the command list are not used by a turn that transforms. Over 16 777 215 the battle power needs
the packs' wide battle power; without it, it stops there.

**Arriving transformed.** The scene command `saiyan.next <character>` ([scenes.md](scenes.md)), before a `battle.with`,
has that character start the next battle as the Super Saiyan: the same unit, full HP and KI and `bp_percent`, without
the card, its KI cost or its animation. It needs the character unlocked.

**The form ends with the battle**, however it ends: the fighter is back in the unit he had (Goku without that memory, as
from a saved game, in unit 57), with the battle power he had before the turn plus what the battle gave. So the map, the
menus and the next battle start in the normal form. This holds for every unit 59 or 75 of the party of a character the
pack does not set to `"never"`, however they got the unit; an enemy's next form (the battle goes on) ends nothing.
A Super Saiyan who falls is back in the unit he had when the round is over, with the battle power he had before the
battle.

A fighter who is attacked before his own turn is hit in his normal form.

| Character | The card goes in the list of | Turns into |
|---|---|---|
| Goku | unit 0 (and 57 and 58, the units with the Kaioken, if the story gives them) | unit 59 |
| Vegeta | unit 80, the party's Vegeta | unit 75, whose command list is the same as unit 80's in the original |

A command added to unit 80 is not in the list of unit 75 unless the pack adds it there too; so the moves a pack gives
Vegeta go in both lists (the card itself is not needed after the turn).

The feature has two ways to be set, and a pack gives all the parameters of **one** of them. The first is Goku's alone,
always and at no KI cost:

| Parameter | Range | Meaning |
|---|---|---|
| `attack` | 1 to 254 | The attack of the command that transforms. |
| `bp_percent` | 100 to 1000 | The Super Saiyan's battle power, in hundredths of what the fighter has when he turns. |

```toml
[[feature]]
name = "super_saiyan_card"
attack = 74
bp_percent = 200
chapters = ["trunks"]
```

The second names the characters and gives the form a KI cost. It has `attack` and `bp_percent` as above, and:

| Parameter | Values | Meaning |
|---|---|---|
| `ki_cost` | 0 to 255 | The KI **each move** of a Super Saiyan costs besides the move's own; the turn of the transformation takes it from the full KI. |
| `goku` | `"never"`, `"always"`, or 0 to 2047 | When Goku may turn: never, always, or while this extended flag is set (a scene sets it with `flagx.set`, `scenes.md`). |
| `vegeta` | the same | The same for Vegeta. |

```toml
[[feature]]
name = "super_saiyan_card"
attack = 74
bp_percent = 200
ki_cost = 10
goku = "always"
vegeta = 20                   # from the scene of his reveal on: flagx.set 20
chapters = ["trunks"]
```

Both characters share the card's attack, `bp_percent` and `ki_cost`. Before a character's flag is set, the card in his
list does not transform: it is used as the attack it is, with that attack's own KI cost, animation and factor. On the turn
that transforms, the attack's own KI cost is asked for by the menu but not paid, as no attack is made.

The KI cost is paid with the move, as the Kaioken's: it is added to the move's own cost when the game takes it. It applies
to the party's fighters who are unit 59 or 75 of a character the pack does not set to `"never"`, however they got the unit,
and not to enemies. The KI stops at 0 and the form stays: a Super Saiyan without KI goes on with the moves that cost no KI
of their own. The menu's "Not enough Ki" check counts the extra too: a move of a Super Saiyan needs its own cost and the
extra (the card of a character who is not transformed yet needs the extra, as the transforming turn pays it and not the
attack's own cost). A Super Saiyan whose KI is not above the cost of his move with the extra **turns back to normal** after
the move, as the Kaioken ends: the unit he had before the transformation (remembered when he turned; Goku's with the Kaioken learned, or Vegeta's, if
none was) and the BP he had before the turn. A charged move ([tables.md](tables.md), "Attack rules") pays its KI and the
extra once, on the turn it gathers (and he turns back there if the KI does not cover them), and nothing at the blow. A unit with endless KI neither pays nor turns back. With `ssj_kaioken`, a Super Saiyan Goku who has the Kaioken on pays
both.

Other forms, of any fighter of the party and with their own numbers and drawbacks, are rows of the tables:
[forms.md](forms.md). A row's card may take the place of this feature's card.

### `ssj_kaioken`

The Kaioken for Goku in the Super Saiyan form. The pack's command list for that form (`tables.md`, unit 59, with
`commands_only = true`) adds the Kaioken to the battle menu; the feature gives the form the Kaioken's rules:

- the Kaioken stays on through the transformation: the Super Saiyan form is kept while the Kaioken is used and when it
  stops;
- the multiplier of the Kaioken is capped, so its factor is at most `max_factor`;
- while the Kaioken is on, every move Goku makes costs `hp_cost_percent` of his maximum HP. The cost leaves him at least
  1 HP; a fighter at 0 HP is left at 0.

The Kaioken's KI cost, its boost and its end are the game's own, as the original gives them.

| Parameter | Range | Meaning |
|---|---|---|
| `max_factor` | 1 to 11 | The largest factor of the boost. The factor is `1 + m / 2`, where `m` is the multiplier the game takes from its table (up to 20); the cap is `m` at most `2 * (max_factor - 1)`. Eleven is the table's top, so it caps nothing. |
| `hp_cost_percent` | 0 to 100 | The percentage of Goku's maximum HP that each move costs while the Kaioken is on. `0` is no cost. |

The feature is for the Enhanced mode only; the Classic game is not changed. The example pack `examples/ssj-kaioken`
(`pack.toml` and `tables.toml`) is the feature with its command list.

### `enemy_scaling`

The enemies follow the party's level. Each enemy of a battle is set to the strength it would have if it had been made for the
party's level, and pays the EXP of that strength:

- the party's level is the mean of its three highest fighters (with the offsets, `base = "weakest"` takes the weakest
  fighter's BP instead, below), and an enemy's own level is the level of its record;
- its HP and KI are multiplied by `q`, its BP by `q^3`, the EXP it pays by `q^2`, and its level becomes the party's with the
  difficulty, where `q = difficulty * (party level + 5) / (enemy level + 5)`; or, with the offsets below, the level the battle's
  kind asks for in place of the difficulty's, where `q = (party level + offset + 5) / (enemy level + 5)`;
- with the party at the enemy's own level and the `normal` difficulty every number is the original's, and the numbers rise and
  fall with the party's level, bosses included, with no floor at the original's numbers;
- the fights the party must lose (the scripted losses of the cheats' list) are left as they are;
- a BP past 24 bits is kept as the mod state's wide BP (`state.md`);
- the enemy power cheat, the Options difficulty and the EXP cheat act on the scaled numbers, after it.

The feature has two ways to be set, and a pack gives all the parameters of **one** of them (a manifest with keys of both is
refused, and so is one that gives only part of a way). The same feature, `enemy_scaling`, takes both, so a pack written for the
first keeps working as it did.

| Parameter | Values | Meaning |
|---|---|---|
| `difficulty` | `easy`, `normal`, `hard` | The factor on the party's level that the enemies are made for: 7/8, 1 or 9/8. Easy is BP x0.67, HP and KI x0.875, EXP x0.77; hard is BP x1.42, HP and KI x1.125, EXP x1.27. Every battle gets the same factor. |

or

| Parameter | Range | Meaning |
|---|---|---|
| `random_offset` | -10 to 10 | The levels from the party's that a **random battle** is made for: the enemy is made for level `P + random_offset`, `P` being the party's level. |
| `boss_offset` | -10 to 10 | The same for every **other battle**: the story's fights, the bosses and the scripted fights. |

A third way is the offsets with one more key:

| Parameter | Values | Meaning |
|---|---|---|
| `base` | `weakest` | The offsets are added to the weakest fighter's BP read as a level, `u - 5` with `u = round(cbrt((P + 5)^3 * b / B))`: `P` the party's level, `B` the mean BP of the three fighters that make it, `b` the lowest BP of the party's fighters. When all have the same BP it is `P`. Without the key the numbers are the ones above. |

For example, three fighters of level 10 with the same BP and a fourth with half of it: `15 * cbrt(1/2) = 11.9`, so the base
is 7. A game before 0.7.9 does not know the key: a pack that uses it says `needs_game = "0.7.9"`, and such a game then asks
for an update (`free-progression.md`, "The weakest base").

The target level is clamped to 1 to 999 (the enemy record's level is that level, and `q` is taken from it, so a party of level 3
with `-10` meets enemies made for level 1). A few party levels, at the offsets of the example pack (`-3` and `+3`):

| Party level `P` | A random battle is made for | A story or boss battle is made for |
|---:|---:|---:|
| 1 | 1 | 4 |
| 3 | 1 | 6 |
| 10 | 7 | 13 |
| 30 | 27 | 33 |
| 46 | 43 | 49 |

**Which battles are "boss".** The game tells them apart by the road the battle took to start. A random battle is the one the
roll of the map starts in its normal branch, which picks the group from the map's zone (`02:D34A`); every other battle is a "boss"
battle: every battle a script starts (Raditz, Nappa, Vegeta, Zarbon, Dodoria, the Ginyu squad, Frieza's forms, the duels), the
battles that the map's roll starts in its story branches (Frieza's first form and the fights of Ginyu's map), and
a boss's next form. The story fights that wait for an HP floor (Zarbon's first form, Frieza's first three forms, the Ginyu duel)
have their floors scaled with the enemy's HP, and a hit cannot skip a floor; the transformations and the scripted losses keep the
exceptions they had (see `free-progression.md`).

The feature is for the Enhanced mode only; the Classic game is not changed. `free-progression.md` is the design with its
numbers, and the example pack `examples/enemy-scaling` (`pack.toml`, no data files) is the feature alone:

```toml
[[feature]]
name = "enemy_scaling"
difficulty = "normal"
```

and the offsets are, in the pack `free-progression` (the weakest base since its 0.6.0):

```toml
[[feature]]
name = "enemy_scaling"
base = "weakest"
random_offset = 0
boss_offset = 3
```

**The player's choice.** In the main story, with a pack of the set that has the feature, the Options' Difficulty page has
a row **Enemy levels**: **Follow the party** (the default) or **Original**. With Original the enemies and the bosses keep
the game's own level, HP, KI, BP, EXP and HP floors, and everything else of the pack stays on (the level cap included).
For a pack with `base = "weakest"` the row offers **+1**, **+3**, **+5**, **+10** and **Original**: the number is the
offset of the story and boss battles, random battles are 3 levels lower, and the default is the pack's own offsets.
The choice is saved with the game, per save slot, and a change applies from the next battle. A chapter does not offer the
row and keeps the pack's own rule (`free-progression.md`, "Turning the scaling off").

### `free_progression`

The story moves on what the party has done, not on how strong it is. The original asks for a level at several turns of its story:
a fight is forced, random battles stop, fighters are lost, a transformation is allowed, a character arrives, all when a level is
reached. The feature gives each of those turns an event of the story in place of the level. Everything else of the story,
and every fight, stays the original's.

What changes:

- **Raditz.** The forced fight with Raditz on the first chapter's map starts when the imposter in the cave has been beaten (after
  the Gohan card, as the original asks), whatever the levels of Goku and Piccolo. Before, it started when Goku reached level 5 or
  Piccolo level 4.
- **Random battles** of the first chapter's map and cave do not stop at those levels any more.
- **The recruits of the Saiyans' chapter** are not lost when Piccolo (or Gohan) reaches a level: they wait for the party to walk
  into the Saiyans, which is the original's other way to lose them, and which stays. (The Remastered story fix already does this;
  with the feature it holds on its own.)
- **Super Saiyan.** In the last fight Goku turns Super Saiyan when a friend falls, whatever his level. Before, he had to be at
  level 47. The group of the fight and the party are still asked for. He becomes the same level 48 Super Saiyan.
- **Goku's arrival at the Ginyu squad.** The original sets one of three arrivals from Goku's level (more training meant a later
  arrival): during the fight with Recoome and Guldo, with Jeice and Burter, or at the last fight. The parameter `ginyu_arrival`
  gives the arrival.
- **Piccolo's return after Porunga.** The original sets his BP from a table of eight values for the levels 33 to 40, and reads
  a wrong value at any other level. At another level the feature leaves his BP as it is.

What stays, and why: the **floors and gifts** that raise a level (they never lower one, and never raise more than one level above
their target), the **caps** (the data pack tables may change them), **Dende's healing** at level 3, **Gohan's rage** at level 11 and
the **Auto choice** of the Kaioken and the Spirit Bomb, which compare the two sides of a fight and unlock an ability: none of them
moves the story. `docs/re/data/free-progression.md` lists every place the story reads a level, EXP or BP, with what each one does.

| Parameter | Range | Meaning |
|---|---|---|
| `ginyu_arrival` | 0 to 3 | Goku's arrival in the Ginyu squad's chapter: `0` is the original's rule (his level decides), `1` the first fight (Recoome and Guldo), `2` the second (Jeice and Burter), `3` the last (Captain Ginyu, with Goku's landing). |
| `level_cap` | 48 to 999, optional | The highest level a character with a level table reaches. Absent, the game's own caps stay (47 or 48). The party's EXP, BP, HP and KI go on past the table on its own curves, Goku's Super Saiyan follows his level, and the enemies follow the party's wide level (`free-progression.md`, "The level cap"). HP and KI go up to 65,535, and every screen shows levels, HP, KI, BP and EXP whole (`free-progression.md`, "The displays"). Stored as two bytes after a prefix, so a slot of a pack that does not give it is the old one byte. |
| `exp_at_48` | 1 to 10 000 000, optional | In a chapter's session, the EXP level 48 begins at on one curve for every member (`chapters.md`, "From level 48 on"). Without it each character keeps its own. |
| `gohan_bp_percent`, `krillin_bp_percent`, `tien_bp_percent`, `yamcha_bp_percent`, `chiaotzu_bp_percent` | 100 to 1000, optional | With `exp_at_48`: in a chapter's session, the character's battle power from level 48 in percent of its curve's (100 changes nothing). |

The six last keys go together, and with `level_cap`: a feature that gives one of them gives them all.

The feature is for the Enhanced mode only. The example pack `examples/free-progression` (`pack.toml`) enables it with
`ginyu_arrival = 3` and, from the pack 0.4.0, `level_cap = 999`. It does not change the enemies, their stats or their rewards: a party that reaches a forced fight early meets it
at the strength it has.

### `party_boosts`

Three objects of the Item screen that act on one fighter act on every fighter of the party. The object is used up once, as in the
original; for the chosen fighter everything is the original's. For every other fighter of the party (the first `$01BB` records in
use) the game runs its own code for the effect, with the same refusals, so the caps and rules are the game's:

- **Guru** (BP +50 percent, "Raise BP by 50 percent."): a fighter who is boosted already is skipped; every other gets the boosted BP
  (his BP plus half of it, at most 9 999 999) and the mark of a boost, and keeps it to the end of the battle, as the chosen one does.
  King Kai's object, which shares the code, is not changed. With the level cap of `free_progression` a fighter whose BP is above
  6 666 666 gets the whole rise in 40 bits (no cut at 9 999 999, which would lower a wide BP), the chosen one too.
- **Porunga's level wish** (the second wish of the Porunga object): a fighter who is at his level cap (47, 48 for Gohan, the cap table
  of the original), who is marked as the original refuses, or who is Goku with the Kaioken on, is skipped; every other gets one level, the BP of
  the level row and the growth of his maximum HP and KI, as the chosen one does. The wish's points and its mark are paid once. With the
  level cap of `free_progression` the game's cap is not the limit: a fighter at 47 or 48 gets his level on the extended rows, up to the pack's cap,
  and is refused only there.

- **Launch** (the object that makes a fighter's attacks the favourite ones, which hit every enemy): in a battle the Item screen gives
  Launch its normal effect three times in four; the other one in four it turns into another effect of its own ("attack everyone",
  object 27), which is left as the original has it. The normal effect marks the fighter (bit 4 of his flags, and the mark beside his
  name) and is refused for a fighter who is marked already. With `lunch = 1`, when it works, every other fighter who is not marked
  gets the same mark, by the game's own step. Launch is for a battle only, as in the original: on the map it answers "can't use".

**No question on whom.** With the switch of an object on, the game's own question "on whom" is not asked: after Use the Items screen
answers it itself with the keys of the original (A on the object's message, Down to the row, A on the party window), choosing the first
fighter, in the party's order, whom the original accepts the object for (Guru: not boosted; Launch: not marked; the level wish: below
the cap, not refused, and not Goku with the Kaioken on). A fighter the original would refuse is passed over; the effect then reaches
everyone else as above. The hooks publish the row for the Items screen in six bytes of the mod state block (`+0x58`, marker `SSDq`).
When the original accepts nobody, or the switch is 0, or the object is not one of the three (or is Launch's alternative effect), nothing
is answered and the choice is the player's, as in the original.

A fighter who is knocked out is not refused by the original for any of the objects, so he is included. The objects are for a battle
only, as in the original. The maximum HP and KI of the other fighters, and the BP of Guru, are put where the chosen fighter's
animation ends (it is a picture of the chosen fighter, with a sound for each step); the values are the targets the game's own code
computed for each fighter. Launch has no animation: the mark is complete for each fighter at once.

| Parameter | Range | Meaning |
|---|---|---|
| `guru` | 0 or 1 | `1` makes Guru act on the whole party, `0` leaves it on the one fighter. |
| `porunga_level` | 0 or 1 | `1` makes Porunga's level wish act on the whole party, `0` leaves it on the one fighter. |
| `lunch` | 0 or 1 | `1` makes Launch's normal effect (the favourite attacks) act on the whole party, `0` leaves it on the one fighter. |

The feature is for the Enhanced mode only; the Classic game is not changed. The example pack `examples/party-boosts` (`pack.toml`, no
data files) enables all three.

```toml
[[feature]]
name = "party_boosts"
guru = 1
porunga_level = 1
lunch = 1
```

### `leader_walks`

The figure that walks the maps is the party's first fighter. Without the feature each map names it ("Field figures",
`art.md`): Goku, Gohan or Piccolo, whoever leads.

```toml
[[feature]]
name = "leader_walks"
goku = "goku"
gohan = "gohan"
piccolo = "piccolo"
krillin = "gohan"
tien = "gohan"
chiaotzu = "gohan"
yamcha = "goku"
vegeta = "gohan"
android16 = "piccolo"
trunks = "goku"
```

- The game has three walking figures. Each of the ten characters names the one that stands for him while he leads
  (`"goku"`, `"gohan"` or `"piccolo"`), all ten are required.
- A character without a figure of the game gets his look from the pack's art: a pose variant of the frames of the figure
  with `when = "leader N"` (`N` the character's number, `art.md`, "Field figures").
- The figure is chosen at every map load, from the first record of the party, in place of the map's choice and of a
  scene's `poke $01d4`. It follows the first record on the free field too: after the Order screen, or after a scene's
  `join`, `leave`, `party.set` or `party.back`, the new first fighter's figure is loaded as soon as the party is free
  again (the game stands still for a few frames while it is read, and its tiles go to the screen over a few frames
  more). The pictures of `leader N` follow the first record at once.
- Redraw Gohan's figure (14 frames, flight and lying included) or Goku's (more). Piccolo's has 6 walking frames and
  none of the flight, which the Enhanced picture then draws with the console's sprite.
