# Battle: damage, EXP, zeni, encounters and enemy groups

How a battle turn turns cards and battle power into damage, where EXP and money change, how random encounters are
rolled and how an enemy group becomes five enemy records. Found for milestone M5 (the cheats screen): every place
a multiplier or an override must act. Read from the code of banks `$00`, `$01`, `$02`, `$05` and `$1D` and checked
headless on the reference replays (`battle`, `landing`, `secret-raditz`, `secret-frieza-*`) and on crafted saves
(`xtask save-edit`, `replay-from-save`). Certainty: "seen" = a run with a patched WRAM byte shows it, "code" = read
in the code only. Routines have no symbol (the file only holds routines that have a Rust function) and are written
as bank:address; tables and variables are named as in `re/symbols.toml`.

## State of a battle

The battle works on two *side records* (32 bytes each, the layout of the party record in `characters.md`): `side_record_a`
(`$7E:1400`) is the party fighter whose turn it is and `side_record_b` (`$7E:1440`) the enemy. A turn copies the fighter's
record from `party_records` (`$0B00`, the offset is the word `$14C3`) or the enemy slots (`$0E00`, offset `$14C5`) into
its side record (05:AE81, 05:AE16) and copies it back when the turn ends (05:9D5B to 05:9D8A). Everything below reads and
writes the side records. Fields used (offset in the record):

| `+` | Meaning |
|---|---|
| 00 | flags; bit 6 = in the battle |
| 01 | unit id (`unit_stats` row; party members use the rows of `party_unit_ids`) |
| 02 | level |
| 03..04 | HP; 0A..0B maximum HP |
| 07..09 | BP (24 bits) |
| 0F..11 | EXP (party records only) |
| 14, 15, 16 | the card in play: first value (attack), second value (defence), symbol (`cards.md`) |
| 17 | the *defence factor* (`unit_stats` byte 9, 20 to 50), copied at the start of the battle |
| 1A | the hand slot the card came from |
| 1B | the fighter's class, `unit_stats` byte 0 (06:E8EE copies it for the party at the start of the battle) |
| 1E | the *attack factor* (4 in every record seen) |

| Variable | Address | Meaning |
|---|---|---|
| `active_side` | `$14C2` | bit 0: 0 = the party fighter acts (side A attacks, side B defends), 1 = the enemy acts. Bit 1: the *counter-attack* (after a dodge the defender may strike back, with the card's second value; 05:BC4D toggles bits 0 and 1, the chance comes from the BP difference). Bit 3: a special attack (05:BB46; its power comes from the attack table through 03:8752) |
| `battle_hit_flag` | `$14CC` | 0 = the attack is dodged ("Goku dodges the attack!": damage is computed, then not applied), non-zero = it hits |
| `battle_hit_class` | `$14CD` | the severity of a hit, drives the animation: 2, 3 or 4 by the damage against the defender's maximum HP (below), 1 a graze, 0 a miss |
| `battle_damage` | `$14CF` | the damage of the turn, 24 bits (it is the number the message prints) |
| `battle_repeat` | `$14DF` | how many attacks in a row the same side has made on the same target (05:B760): 1, 2, 3... |
| `battle_exp_award` | `$14F3` | the EXP of the battle so far, 24 bits (sum of the defeated enemies) |
| `battle_drops` | `$14F6` | three bytes: the objects the enemies drop (`$FF` = none) |
| `enemy_count` | `$0EA0` | enemies still standing |
| `enemy_formation` | `$0EA5` | which screen formation the group uses (computed by 01:B8DE from the count) |

## Which fighter a palette shows

A unit that borrows a battle picture (`sprite_like`) has the same sprites and the same colours as the unit it borrows
from; only its record keeps its own id (`+01`). What tells the two apart on screen is the OBJ palette of the sprites,
read with the work RAM. Certainty: "seen" (the 27 reference and `secret-*` replays, frame by frame, and a crafted
group holding unit 15 and a unit 105 that borrows its picture); the code that assigns the palettes was not read.

**Which frame of work RAM.** A frame is drawn from the sprites as they stood at its start, so it goes with the work RAM
as it stood **before** the frame ran (the end of the frame before). The work RAM at the end of the same frame is one
frame ahead: at a change of turn the new side records are already there while the last picture of the old fighter is
still shown (the game takes the sprites off the screen on the next frame).

With `mode` = `$0024` without bit 7 (the fade bit), all read from that work RAM:

| View | OBJ palette | The fighter drawn |
|---|---|---|
| Formation (`mode` 2: the opening and the command screen of every round) | `k` = 1, 2, 3 | the enemy of slot `k - 1`: the id at `$0E01 + $20 x (k - 1)`, when bit 6 of the slot's flags is set |
| Action (`mode` 4), not the refusal (below) | 1 | the party fighter, `$1401` |
| Action (`mode` 4) | 2 | the enemy, `$1441` (also after the knock-out, when the flags at `$1440` have lost bit 6) |
| Action (`mode` 4), the refusal: `$1421` = `$24` or `$A4`, `$1422` = `$42` | 1 | **not named**: see below |
| Leaving (`mode` 0 with `$0061` = 1: after "You ran!", while the screen fades out) | as in the formation view | the enemies of the formation, which is still on screen |
| Menu (`mode` 3 with `$0061` = 1: the battle's Menu, and the command screen after it until the round starts) | as in the formation view | the enemies of the formation |
| Formation, leaving or menu, a fighter drawn as BG tiles | any | the enemy of slot 3 (left of the screen) or 4 (right) |
| Any other mode | any | **not named** |

- **The formation view shows only enemies**, and the side records do not describe it: they are zero in the first
  opening and keep the last turn's fighters in later rounds and battles (a command screen of `story-1` has the party's
  unit 0 in `$1401` while palette 1 draws the enemy of slot 0). So a lone enemy (slot 0) is drawn with palette 1; the
  two of a group of two (slots 1 and 2) with palettes 2 and 3. Slots 3 and 4 (groups of three to five) have no OBJ
  palette: they are BG tiles, told apart by the side of the screen: slot 3 is the left end of the row and slot 4 the
  right one (seen: `ssd-game`'s `battle_formation_real_rom` changes one slot's unit and compares the pictures).
- **`$1422` = `$42`** held on every frame of Vegeta's "I don't want to!" (about 85 frames, four replays), and on no
  other action frame with palette 1 on screen. Vegeta is drawn with palette 1 before any record names him: `$1401` is
  zero or an old value. The other values seen on those frames are `$02` and
  `$C2` (so no single bit of the byte tells). `$1421` holds `$24` on those frames (`$A4` on the first): the animation
  playing. Both are needed: an Exploding Wave puts `$42` in `$1422` too, with `$17` in `$1421` (seen: a party member
  who borrows an enemy's picture was drawn as that enemy). The bytes are not decoded further.
- Match with the rule, in palette-frames, comparing the colours of the palette with the colours the named unit is
  otherwise drawn in: formation 13 148 of 13 193; palette 2 in action 34 556 of 34 556; palette 1 in action with `$1422`
  not `$42` 34 433 of 34 615.
- **Exceptions.** The other 45 formation frames are a scripted picture before the last fight against Frieza
  (`secret-ssj-frieza` and the two endings): Goku is drawn with palette 1 in mode 2 while slot 0 already holds Frieza.
  The other 182 action frames are Goku turning Super Saiyan (new colours, `$1401` still 0; the same fighter). In a run of
  a crafted group of five whose recorded input left the battle, the formation faded out in mode 0, where the rule names
  no one.
- **Effects** may use palettes 1 and 2 too (a beam was seen on palette 2); the rule is about sprites already known to be
  a fighter's.
- **One fighter a palette.** No frame had two figure-sized groups of sprites (24 x 32 pixels or more, over 12 pixels
  apart) on palette 1 or on palette 2, so no replay shows two party members at once. The code was not read for a joint
  attack; if one drew two members with palette 1, both would get the name in `$1401`.

## The damage (party to enemy and enemy to party)

One routine computes it for both directions: **05:B7FC** (entry with `Y` = 3) and **05:B801** (`Y` = 2) share the body at
05:B804. They are called by the battle's attack states (05:8AF1 calls B7FC; 05:899C and 05:8BED call B801). The hits of the reference
fights were computed with the shift of B801. Seen: the first hit of the reference battle (Goku on a
Saibaman, 19 damage) and the second (Piccolo, 15) are reproduced to the unit by the formula below with the numbers in
the records.

With `BPa` and `BPd` the attacker's and defender's battle power, each *plus 25 percent* if the fighter's card symbol equals
its class or is 7 (05:B6F2, `cards.md`):

1. `va` = the attacker's card value, `+14` (or `+15` for a counter-attack, `$14C2` bit 1); a Z (8) counts as 10 (05:B7A5).
   `K` = the attack factor `+1E` (for a special attack the factor of the attack table), plus twice `$14D3` (1 when the
   target dodged); doubled when the attacker is the party's unit 9 (Gohan) and `$14EA` bit 6 is set.
2. `P = BPa * (va + 4) * K + (BPa - BPd)`: the BP difference is added when the attacker is the stronger and subtracted
   when it is the weaker (the sign decides the branch of step 5, 05:B807 and 05:B87C).
3. `vd` = the defender's card value, `+15`, Z = 10; `n = $14DF`. `F` = the defender's `+17` (05:BBBC adjusts it in a few status cases, `$14C7` bit 6; plain `+17` in the reference
   fights). `D = (BPd * (max(vd - n, 0) + 1 + 4) * F / 10) >> (Y + 1)`: a shift of 3 for B801, 4 for B7FC.
4. **damage = P / D**, stored in `$14CF`..`$14D1` (saturating to `$FFFFFF`; 1C:806C multiplies 24 by 16 bits to 40 and
   1C:8136 divides 40 bits).
5. `$14CD`: when the attacker is the stronger (the normal case) 4 if the damage reaches three quarters of the defender's
   maximum HP, 3 if it reaches an eighth, else 2; the weak attacker gets 0 for a damage of 20 or more and 1 below. Some
   story fights then force or limit it (group 5, Raditz; groups `$38` and `$39`, Zarbon).

Worked check (seen, `battle` replay, hit 1): Goku BP 416 with a card of value 5 and symbol 1 (his class), so 520; the
Saibaman BP 326, card value 4, `F` = 30, `n` = 1, `K` = 4: P = 520 x 9 x 4 + 194 = 18 914; D = 326 x (3 + 1 + 4) x 30 / 10
>> 3 = 978; 18 914 / 978 = 19. Hit 2 (Piccolo, BP 408, symbol 3, no match, `n` = 2): P = 13 138, D = 855, damage 15.
Forcing the symbol to 7 on hit 2 gives 19 and to 0 on hit 1 gives 15, which is the 25 percent (seen).

### Where the damage reaches HP

05:A435, the attack's resolution step (called from the states at 05:89B8, 05:8BB3 and 05:8C70 once the damage is known),
does the following in order: if `$14CC` is 0 it returns (dodge, nothing is applied); if the damage `$14CF` is 0 it returns;
else it calls **05:BDDC**, which takes the defender's side record (`05:B6C0`: the *other* side from `active_side` bit 0),
subtracts `$14CF`/`$14D1` from its HP word (05:BE04 to 05:BE0A) and returns carry clear when the HP went below zero
(code: when `$1700` bits 0 and 1 are 1 or 2 it first redirects the damage to the other side's record, and at 3 it applies none). BDDC
has one caller (05:A435 at 05:A46B) and is the only place a hit lowers HP: watching the HP bytes over the reference battle
and the Raditz fight shows no other writer than BDDC, the KO routine 05:A9AA (HP set to 0) and the record copies. The story
protections run after it (05:A484 to 05:A4A6: the Ginyu fight, group `$51`, sets the enemy's HP to 1 instead of letting it
die until its scripted moment).

Direction: the defender is the enemy slot (`$1440`) when `active_side` bit 0 is 0 (party attacks) and the party fighter
(`$1400`) when it is 1. The message "N damage!" is printed afterwards from `$14CF`, so a change made to `$14CF` before
BDDC subtracts shows in the message (seen: damage doubled, "38 damage!" printed, enemy HP 55 to 17).

**Where a damage or defence multiplier acts.** At the entry of 05:BDDC: if the defender is side B multiply `$14CF`..`$14D1`
by the damage cheat; if it is side A divide by the defence cheat (keep at least 1 when it was positive, saturate at
`$FFFFFF`). Seen (patch at 05:B9BD, the store of the result, equivalent): damage x2 in the party-to-enemy direction gave 38
and 30 where 19 and 15 were; defence /2 in the enemy-to-party direction turned Raditz's first hit on Goku from 16 into 8 and
Goku's HP from 210 to 202 instead of 194.

## EXP and money at the end of a battle

- Each defeated enemy: 05:A9AA (the KO routine, called when an enemy's HP reaches 0) calls **1D:8C33**, which adds the enemy's
  EXP (`unit_stats` bytes 11 to 13, 24 bits) to `battle_exp_award` (`$14F3`..`$14F5`).
- At the end of the battle the state at **05:8FAA** runs once per frame (index `$14F9` steps through the nine party
  records, `$20` bytes a frame): for every record with flag bit 6 set (and unit id not `$4A`) it adds `$14F3`..`$14F5` to the
  record's EXP (`+0F`..`+11`, 05:8FC8 to 05:8FDA), then calls 03:841E (the level-up check). Every fighter gets the full
  amount; there is no split. `$14F3` is cleared at 05:970A (battle start) and 05:97E3 (battle end).
- **EXP multiplier**: scale `$14F3`..`$14F5` once, at the return of 1D:8C33 (or after the last enemy dies, before 05:8FAA
  starts to add). Seen: x3 at the return of 1D:8C33 turned the Saibaman's 9 EXP into 27 for Goku (`$0B0F`, 9 to 27) and
  the victory message ("N XP gain", read from `$14F3`) printed 27.
- **Money.** A battle gives no money: nothing in the battle code writes `zeni` (`$01B4`), and in the 48 036 frames of the
  `story-1` replay (about seven battles, the level-up of the first chapter) the byte is written only at power-on (seen). The only writers in the ROM are
  01:D7F9 (a map object event adds the amount in `$0D53`, capped at 999), 03:A790 (selling an object adds its price, capped at
  999), 03:A640 (a credit of half a product plus a figure, not decoded; capped), and the payments 01:988A (`zeni` minus
  `$10C6` when `$01D6` bit 6 is set), 03:A66B and the shop's buy (03:A914, `menus.md`). The cap 999 (`$03E7`) is a constant
  of each of those routines. A "maximum zeni" cheat is therefore a plain write of 999 to `zeni` (a word), at the moment
  the cheat is switched on and again whenever the money is shown or spent (every frame is simplest). The battle drops
  objects, not money (05:8F4D, up to three objects in `$14F6`, refused when the list is full).
  The ROM holds six writers of `zeni` in all (a scan of the store instructions to `$01B4`: 01:98A5 and 03:A68A payments, 01:D80A, 03:A661, 03:A7AC, 03:A975), and the one that is a gift is
  01:D80A, the tail of 01:D7F9, a target of the script event table at 01:D43B (event number 20, read from `$072E` by 01:D433 and 01:BF44): it adds the word `$0D53` to the zeni, capped at 999. Two scripts set
  the amount (03:9D0E and 03:A226 store 40 in `$0D53`). The money multiplier of the difficulty presets scales `$0D53` at the entry 01:D7F9 and lets the event run (seen: 40 added to 100 zeni gives 180 at x2, 120 at x1/2, 140 at x1).

## Enemy groups

`encounter_group_index` (`$0EA3`) names a row of `encounter_groups` (five unit ids, `$FF` empty). Two routines turn it into
battle records; the standard battle set-up 01:F4A2 calls them one after the other, and 00:961A and 05:9852 (a form change
of Frieza, groups `$54` and `$6E`) call the same pair:

1. **01:F692** clears the five enemy slots (`$0E00` + `$20` x slot) and copies the row: for every id that is not `$FF` it
   sets the slot's flag byte (`+00` = `$40`), its unit id (`+01`) and a copy of the id at `+1C`, and counts them in
   `enemy_count` (`$0EA0`); then 01:B8DE derives the screen formation `$0EA5` from the count.
2. **01:F719** fills the records from `unit_stats` for every slot whose flag is set: `+02` level (row byte 1), `+03` and `+0A`
   HP (bytes 2..3), `+05` and `+0C` KI (7..8), `+0E` (byte 10), `+17` (byte 9), `+1B` (byte 0), and `+07`..`+09` BP: the
   row's BP minus its two low decimal digits read as one byte, plus or minus a figure from a small table (01:F7F2, picked by
   the digits), decided by the random generator (the Saibaman row says 441 and the record had 326, seen).

The formation is a function of the count alone: 1 enemy uses slot 0, 2 use slots 1 and 2, 3 use 0, 3 and 4, 4 use 1 to 4, and 5
use all (slot 0 is the centre; the `catalogue --kind encounters` rows show it: a two-enemy group is `-, X, Y, -, -`). 01:F719
even starts at slot 1 when the count is even, so a patch that changes the count must also move the units into the slots of the
new count's formation.

- **Random or story battle.** The only caller of the group pick `02:D34A` is `02:D250`, in the normal-battle branch of the
  roll that starts a battle (`02:D241`); a script's battle pokes `$0EA3` and the mode itself, and the story branches of the roll
  (carry set from `02:D289`) never pick. So a hook at the pick's `RTL` (`02:D37C`) sees every random encounter and nothing else,
  and a hook at the builder's `RTL` (`01:F7F1`) that finds the mark knows the battle it builds is random. The scaling with offsets
  does that (`free-progression.md`, "The offsets"); the cheats' own mark (`RANDOM_ONLY`) is the same idea, kept in the cheat block and
  set only while a battle cheat is on.
- **Enemy power (HP and BP)**: at the return of 01:F719 (01:F7F1) multiply, for every slot with flag `$40`, the HP word `+03`
  and the maximum `+0A` (saturate at `$FFFF`) and the BP `+07`..`+09` (saturate at `$FFFFFF`; the largest row BP,
  10 000 000, times 5 would overflow 24 bits). It runs at every battle start and at every form change, which is wanted. Seen:
  x2 turned the Saibaman's HP 55 to 110 and BP 326 to 652, and the first hit on it from 19 into 9.
- **Enemies per battle**: at the end of 01:F692 (before 01:B8DE, or call 01:B8DE again): take the group's units, repeat or
  drop them to the wanted count (1 to 5) and write them into the slots of that count's formation, set `enemy_count`. Seen
  (two Saibamen from a group of one): slot 0 emptied, slots 1 and 2 given flag `$40`, id 4 and `+1C` = 4, `$0EA0` = 2 at the
  `JSL 01:B8DE` of 01:F6D7: the battle shows two Saibamen with 55 HP each. Apply it to random encounters only: story groups
  (bosses, the scripted fights) must keep their units. A random encounter picks its group at 02:D34A, which runs only on the
  normal-battle path (below), so a flag set there tells 01:F692 which battles may change.

## Enemy scaling: what the battle code keeps absolute (found for the mod `enemy_scaling`)

The hooks of `enemy_scaling` (`docs/mods/free-progression.md`) sit at the `RTL` of the record builder (`01:F7F1`) and at the `RTL`
of the EXP award (`1D:8C66`). What the code around them showed, read in the listings and run on the replays named:

- **The EXP award** (`1D:8C33`) takes the defeated slot from `battle_enemy_offset` (`$14C5`, divided by 32), the unit of that
  slot from the byte table at `$7E:17C1` (one byte a slot), and adds the 24 bits at byte 11 of that unit's row (14 times the unit)
  to `battle_exp_award`. `X` still holds the row's offset at the `RTL`.
- **A fighter who is knocked out keeps bit 7 of his flags.** The KO routine (`05:A9AA`) clears bit 6 of the side record's flags
  (`$C0` becomes `$80`) and the copy back puts them in the party record: `secret-ssj-frieza` shows `$0B20`, `$0B40` and
  `$0B60` going from `$C0` to `$80` as Piccolo, Krillin and Vegeta fall. The end-of-battle EXP loop tests bit 6, so a fighter who is down is
  paid nothing, while the party list (bit 7 or bit 6) is unchanged for the whole battle.
- **Four enemies withdraw at a floor of HP** (`05:A4F5`, called from the hit step `05:A435` for a side-B target that is still alive):
  Frieza's first, second and third forms (units 53, 54 and 55) at 300, 20 and 50, and Zarbon's first form (unit 30) at 30. When the
  HP after the hit is at or below the floor it becomes the floor, the record's flags are cleared and the EXP award is called
  (`05:A528`, as the KO routine does), which ends the fight with the enemy gone and its reward paid. A floor above the unit's
  maximum HP is therefore harmless (the first hit that leaves the enemy alive ends the fight).
- **The second form's fight** (group `$54`) is judged at its end by an absolute HP (`05:9802`): below 21 the story goes on
  (game mode 0), otherwise the generic checks follow.
- **The Ginyu duel** (group `$51`) keeps its enemy at 1 HP when a hit would kill him, until `$15F1` is 2 (`05:A48C`).
- **How the hit step reaches them** (`05:A435`, read for the mod): after `05:BDDC` the carry is clear when the HP went below zero
  (`05:A46E`); a hit that leaves the HP at 0 goes the same way, to `05:A484` (the Ginyu guard, then the knock-out `05:A9AA`). Only a
  hit that leaves the enemy alive reaches `05:A4F5`. So the floors are not clamps: a hit from above a floor to 0 or below kills the
  enemy outright, in the original too (its HP is small against a hit). The Ginyu duel is the only clamp, and it is in the knock-out
  path. The swap is Ginyu's own command (`$B7` = `$4D`, `05:A2BE`; the body swap itself `05:D274`, which sets `$15F1` to 2): the
  routines that read the enemy's HP in bank `$1D` are the displays, not the choice of command. The second form's fight (group
  `$54`) is judged at its end by the HP the withdrawal left in the first enemy slot (`05:9802`, `LDY $0E03`; `05:9805`
  `CPY #$15`, `05:9808` `BCC`: below 21 the story goes on with mode 0).
- **The special attack's chance** (`05:BA8B`) is `10 + the attacker's level + its +0E byte - the card (a Z is 10) - the defender's
  level`, capped at 24, against the random byte masked with `$1F` (`$0F` for two animations), so the levels of the two records
  matter and a record's level is a number the battle reads. The same `+02` is read for the choice of an attack animation
  (`05:AF9E`: `level - 1`, capped at 47, over 6, with the card value) and compared with 47 (48 for Gohan) in `05:D12A`.
- **The game raises Vegeta to level 17 when it builds his record** (`00:8A46`): on a crafted save with Gohan, Krillin and Vegeta
  at level 1, the scaling read the mean 6.33 (1, 1 and 17) at the first battle, as the HP it gave the first form of Frieza shows.

## Drops, the award and the next fighter (found for the pack's drops and weighted objects)

- **The drop pick** is `05:B131`, called by the victory state at `05:8F33` after the EXP message. It sets the three bytes `$14F6`
  to `$FF`, rolls the low four bits of `rng_seed_a` against a four-byte row of the table at `1D:934E` (the group's, two pairs of
  threshold and object), and for group `$36` and `$68` forces an object in (`02` and `0B`). The state `05:8F4D` then gives them one
  at a time: it refuses all when `item_count` is 24, else takes the first byte that is not `$FF`, starts message `$64` with the
  object in the name slot (`$1640`, type `$40` in `$1641`), and adds it with `1D:8AA2`. A drop of a unit therefore only has
  to write an object into a free byte of `$14F6` before `05:B19C`; `05:B17F` (after the table's loop) is the point for an
  original group, and a new group, which `tables` sends past the table, takes it at `05:B152`'s hook.
- **How likely a drop is.** The row's two pairs are tried in order against one number from 0 to 15 (`rng_seed_a & $0F`). A pair
  gives its object when its threshold is above the number, so the first pair's chance is its threshold in sixteenths: 16 is always,
  0 never. After a success the number is set to 15 for the next pair, which then only succeeds at a threshold of 16;
  after a miss the threshold is taken off the number, so the second pair has its own sixteenths of what is left. A battle of the
  map therefore leaves one object at most, except where both thresholds are 16 (some story groups). The object depends on the
  group alone: how many enemies are beaten, their units and the party's luck do not count. Many groups have a row of zeros.
- **The cheat "Always drop"** (`mods::drops`, `mods::choices`) rewrites the three bytes at `05:B17F` with every object of the row
  whose threshold is not 0, and lets no roll of a data pack's drops and loot fail. The two forced objects come after it, as
  they do in the original. `battle_rules_real_rom` wins the same battles with it and without it.
- **The member's EXP** is added at `05:8FC8` to `05:8FDA` for the record at `Y` (`$14F9`, `$20` a frame); `05:8FC6`, in front, is
  where a bonus for one member is added to the record without touching the award that every member and the message share.
- **Who acts next** is `05:B20E` (`JSL` from `05:84DA`): among the party records in the battle (bit 6 of `+00`) whose `+18`
  has bit 7 set and is under `$F0`, the one with the highest card values `+14` then `+15`; equal values go to the higher `+0E`
  (`05:B239` compares it, `05:B254` keeps the best one's), and equal bytes to a roll of `rng_seed_a` bit 6. It then does the
  same over the enemy records at `$0E00`. A result is `Y` (the party's) and the counts in `$03` and `$04`.

## The rules a player adds

Remastered only, off by default, read by the hooks from one byte of the mod state block (`ssd_game::mods::choices`,
`docs/mods/state.md`). `battle_rules_real_rom` plays each in a random battle met on the first map, to the state after it.

- **A random battle, and no other.** The rules below act only when the battle's group was picked by `02:D34A` (see "Random
  encounters"): the hook at `02:D37C` leaves a mark, the record builder takes it, and a battle built without one (a script's, the
  roll's own story branch, a change of form, a trial) is a story battle for them.
- **What the game's money is worth.** The 30 shops (place list `03:982F`, stock lists from `03:9851`) charge one price for an
  object everywhere (`01:CB8B`), on Earth and on Namek. The cheapest healing object, 25 HP, costs 3 and every shop has it; 50 HP cost 6; all
  the HP, or all the KI, 10. An object sells for what it costs, so a drop is worth 3 to 20. The story's event pays 40, twice in
  the game. The purse holds 999.
- **Zeni from battles** (`mods::battle_money`): 1 zeni, and 1 more for every two enemies past the first (1, 1, 2, 2, 3 for one to
  five). A twentieth to a tenth of the cheapest healing object would be less than the smallest amount there is, so the pay starts
  at 1, a tenth of the object that heals everything, and grows slowly: a few battles pay for a small heal, and a drop stays the
  better find. The enemies counted are those the battle began with (`$17C1`) and the forms they left behind. The money
  multipliers of the cheats apply; the message tells what went into the purse, and has no line when it is full.
- **Quick win** (`mods::quick_win`): the enemies standing have together less than half the BP of the party members standing
  (`2 * enemies < party`, exactly half is fought; the Kaioken and the BP a data pack or a cheat gives count, as the records
  hold them). Judged once, when the battle's records are complete (`00:907E`) and before anything is drawn. A battle that passes takes
  the road of the end of the commands (`01:9E75`) to the action view. In place of the first attack (phase 1, `05:844E`) the
  enemies are beaten: each pays its EXP through the award (`1D:8C33`). Phase 2 then loads the sky, the message box and the
  letters, which the victory shows and does not load itself, and at its last step (`05:8887`) the state becomes the one the
  last blow leaves (`05:9FD1`: `$15FA` = `$80`, phase `$13`). From there everything is the original's victory: message,
  objects, zeni, levels, the way back. The original's debug switch (`$1700` bit 7, `05:8235`) ends a battle from any state in the same way.
  The commands' screen has asked for its fade in by then (`$0716`, with `field_state` 2 to be set at its end from `$27`): it is
  withdrawn, or it would take the action view out of its state, and the mosaic (`$2106`) that it would have undone is
  undone. Nothing has been spent: no card, no KI, no turn.
  Always fought: a battle that is not a random one (above), one with an enemy that has a next form, one the Scouter reads
  (`$01AE` bit 7), and any with a story state on (`$1648` bit 7, `$01D6`, `$01E7` bit 1). The roll by which an enemy runs away from a
  far stronger party (`01:F890`) comes with the commands, so a battle won at once is never lost to it.

## A paralysed fighter

Object 7 ("paralyses an enemy for one attack", effect at `01:DFCC`) writes byte `+19` of the chosen enemy record: bit 7
set and the low bits one more than before, so `$81` on a free enemy. It also sets bit 7 of `$0C35`. Some of the
enemies' own moves mark a fighter the same way through the defender's side record (`05:A90D`). Read in the code; the
turn check and the round's end were also run on the real code (`cell_rules_real_rom`), both for a party member.

- **The turn** (`05:85BB`, for either side): with bit 7 of the actor's `+19` the action is replaced by battle message 85,
  "{name:1} can't move!". The byte loses 1 unless that would clear bit 7.
- **The round's end** (`05:9768`): a record whose byte is `$80` is cleared, the party's and the enemies'. So `$81` costs
  one action: this round's if it is still to come, else the next round's.
- **While marked** the fighter does not dodge (`05:B5EF`) and does not counter-attack (`05:BC10`).
- **A counter-attack** is granted in `05:BC10`, which turns the sides at `05:BC48`. Its blow takes none of the three hit rolls
  (`05:89A0`, `05:8D7C`, `05:8B44`), so a rule on whether a blow lands has to act there too (a form's accuracy does).
- **A battle's start** (`06:E86D`, `06:E8BD`) clears the byte of all fourteen records.

## An enemy's next form (found for the pack's `next_form`)

The original changes Frieza (and withdraws a few others) by ending the battle and starting a new one, not inside the battle.
Read in the code; the mod's own road was run on the real game (`enemy_form_real_rom`).

- **The floor** is tested in the hit step, after the HP subtraction (`05:A46B`, `JSR` to the 16-bit subtract at `05:BDDC`;
  carry clear means the HP went under zero). `05:A4F5` holds four units at a floor of their own: `$35` at 300 HP, `$36` at 20,
  `$1E` at 30 and `$37` at 50. Such a unit is set to its floor, its record's flags are cleared, its EXP is paid at once
  (`05:A528` calls the award `1D:8C33`) and the battle is won. That is why the pack refuses `next_form` on units 30, 53, 54
  and 55: they keep this road.
- **The win** (`05:9010`) shows, for side B units `$1E`, `$35` and `$37`, the enemy's own battle line (battle messages 314,
  248 and 257), then sets battle phase `$16` (`05:906A`). Phase `$16` (`05:9115`, in the phase table at `05:834E`) shows
  battle message 61, "{name:1} is transforming...", and ends the battle (`05:97C9`).
- **The next battle**: the battle end (`05:97EA`) with phase `$16` goes to `05:983A`, which picks the next group from the unit
  that changed (`$1F` to group `$39`, `$36` to `$54`, the rest to `$6E`), writes it to `$0EA3`, calls the group loader
  `01:F692` and the record builder `01:F719` (`05:9852`) and sets game mode 2: a new battle with the next form.
- **The record builder** `01:F719` (`RTL`, 8-bit A and 16-bit X) fills, for each enemy record whose flags byte `+00` is not
  zero, the HP and its maximum (`+03`, `+0A`), the KI (`+05`, `+0C`), `+0E`, `+17`, the level `+02`, the class `+1B` and the
  BP `+07` to `+09` (with a small random part) from the unit in `+01`. It does not write `+01`, `+1C` or the flags; with an even
  number of enemies it starts at slot 1. So a single slot is rebuilt by giving it the unit and hiding the others' flags.
- **The EXP award** `1D:8C33` pays the record at `$14C5 / 32`, with the unit read from `$7E:17C1` (one byte a slot, written
  at the battle's start, `05:973E`), adding the row's EXP (24 bits) to `$14F3`.
- **The working copy**: during an attack the defender is the side record `$1440` (side B), copied back to its slot when the
  attack is over. A write to the slot alone in the middle of an attack is lost; at `05:9FA8` the copies are back and the
  slot can be changed. Giving a slot another unit there (record `+01` and `+1C`, and the side record) makes the formation,
  the action pictures and the names follow at once.

The mod's change takes the second road inside the battle: the hit step (`05:A46E`) keeps an enemy at its floor standing and
marks it; at `05:9FA8` the award pays the form left behind and the record builder rebuilds that slot alone; the hit's
battle message (1, or 84 for a drain) is given the pack's line and message 61 as pages of its own.

## Random encounters

The map's per-frame code (00:976A, every frame) calls **02:D1F6**; the zone logic runs from 03:F163 every 64 frames
(`$4F & $3F` = 0, 12 309 calls in the reference traces against 214 for the zone code). Variables: `encounter_timer` (`$AA`),
`encounter_level` (`$0D8A`), `encounter_zone` (`$0D8B`), `battle_counter` (`$01B0`, `$01B1`), `map_id` (`$01A0`).

- **Zone and level** (02:D37D, 02:D38B): the leader's position is looked up in a list of rectangles per map
  (`encounter_zone_pointers`, pointers at 02:D4A4, rows of x range, y range and a zone number); the zone number goes to
  `$0D8B`, and `$0D8A` becomes the byte of `encounter_zone_levels` (02:D62A, four bytes a map, indexed by map x 4 + zone) plus,
  when the byte is not 0, 1 when flying (`$01BC` bit 0) and 1 more then if `$01BC` bit 6 is set. The byte is 0 (no encounters) or 1 in the ROM. With `$0D8B` = 0
  or `$0D8A` = 0 there are no encounters.
- **The roll** (02:D21D to 02:D23D): only on frames where `$51` bit 0 is clear, and while walking (a d-pad bit of `$44` held) or
  flying (`$01BC` bit 0). `$AA` counts down one a frame (it is reloaded with `$3B` = 59 at 02:D221 when it goes negative: a roll
  every 60 counts, 120 frames in the reference flight); at the roll `r` = (`$51` & 15) + 1 and the battle starts when
  `$0D8A >= r`, else `$0D8A` grows by 1 (the chance of a battle rises roll after roll until the zone logic resets it).
- **Starting the battle**: 02:D241 calls **02:D289**. It returns carry *set* when a story battle was started (maps `$16` and
  `$18`, 22 and 24, below) and carry *clear* for a normal one; then 02:D245 branches on the carry. For a normal battle
  02:D247 adds 1 to `$01B0`, 02:D34A picks the group (the map's pointer at 02:D6EA (`encounter_group_pointers`), rows from 02:D74A: eight
  group numbers per zone, one chosen by `$51` & 7), the screen transition starts and a few more bytes are set.
- **Story battles ride the same roll.** On map 22 (`$16`) with bit 0 of `$0183` set, the roll that comes with `$01B0` of 5 or
  more starts Frieza's first form (group `$53`, scene `$42`) and clears the bit; on map 24 (`$18`), with story flag 0 set and
  flag 8 clear, `$01B0` of 3 or more (a coin flip at 3 and 4, `$4F` bit 0) gives scenes `$3D` (group `$59`) and then, at the
  fourth, `$3F`. `$01B0` counts the *normal* battles of the map, so a map-22 or map-24 chapter cannot advance without
  normal encounters being counted.
- **Random battles off, without touching story battles.** Wrap 02:D289: after it returns with carry *clear*, set carry (the
  caller then returns at 02:D284 and nothing starts); on maps `$16` and `$18` also add 1 to `$01B0`, as 02:D247 would have,
  so the counter the story reads still advances. Seen: on the `landing` replay the roll at frame 5 430 (`$0D8A` = 6, carry clear,
  group 3) is suppressed and the flight goes on with no battle; on `secret-frieza-forced-battle` (map 22, counter 5) and
  `secret-frieza-random-encounter` (map 24, counter 3) the roll arrives with carry set and Frieza's group starts in the very
  same frame as without the patch (frames 2 484 and 2 724; the screens match the unpatched run frame for frame).
- **Encounter rate x1/4 to x4.** The rate is the roll interval. Faster: after the reload of `$AA` cap it (`$AA` = min(`$AA`,
  59 / m)). Seen: capping at 29 doubled the rolls (every 60 frames instead of 120: 5 070, 5 130, 5 190 against 5 070, 5 190,
  5 310), capping at 14 gave one every 30. Slower than 1: the cap cannot be used (the countdown is a signed byte: a value
  of 128 or more is already negative); skip the roll instead, i.e. in the wrapper of 02:D289 veto a normal battle with
  probability 1 - m (the veto is the one proved above; the probability is the wrapper's own random number, not the game's).
- **Chain battles** (code): after a normal battle started in the air (`$01BC` bits 0 and 6 set) 02:D262 to 02:D281 may queue up to
  two more in `$01BF` (bit 7 plus a count drawn from a table at 02:D49C); while it is queued 02:D3EF clears `$AA` and sets
  `$0D8A` to 15, so the next roll fires at once. The table's eight entries are four of none, three of one and one of two, so half
  of the battles met in fast flight bring another on the first step after them. Remastered drops the queue at the next frame
  (`cheats::frame_events`). A veto at 02:D289 also stops the chain. Not decoded: `$01BE`, and which
  byte the Bubbles object ("no random battles for a while", `menus.md`) sets.

## Using an object: where it leaves the list

An object used from the Item screen, on the map or in a battle, is removed by its effect routine's last step: it zeroes the
entry (`$0100,X` and `$0101,X`, `X` the entry's offset) and calls **01:C639**, which compacts the list over every entry whose
attribute byte is 0 and subtracts 1 from `item_count`. 01:C639 has 13 callers; the ones that are item effects are, by the return
address (`JSL` return pushed on the stack): **01:DDF3** (the common tail: healing objects, the stat objects, Scouter, Bubbles,
Yajirobe, Korin, Shenron, the card objects), **01:EB33** (Vegeta), **01:EBB3** (Escape), 01:E35E (the end of Porunga's wishes),
01:DD8A. The others are not uses: 01:8E4F (Drop), 03:A899 and 03:A8C8 (the shop), 01:D844 and 01:DBD1 (the story removes an object
by id), 01:D9FD, 01:C6AB and 1D:8AB9 (the battle's helper that takes back the last entry).

Seen with `ret` of the call stack at 01:C639 on crafted saves (the object first in the list, a battle with Raditz or the first
map): ids 2 Bulma, 5, 6, 7, 9, 10, 14, 16 (Scouter), 18 (Yajirobe), 21 (Bubbles), 25 and 8 (Korin) return to 01:DDF3; 19 (Vegeta)
to 01:EB33; 22 (Escape) to 01:EBB3. Ids 15 (Porunga), 20, 23 (Dragon Radar) and 24 were not consumed in the window run (the
effect or the "can't use" message was still going) and 01:DD8A, 01:E35E were not reached.

**Endless items**: wrap 01:C639 and, when the return address is one of the effect tails above, put the entry back instead of
compacting: write the object id (`$0D7C`, `menu_item_id`) and its attribute byte (`item_attributes[id]`, bit 0 clear) at
`$0100,X`/`$0101,X` (`X` is still the entry's offset at the entry of 01:C639) and return without the `DEC item_count`. Seen
(Bulma in a battle, hook at the 01:C639 entry): Goku healed 50 to 75, `item_count` stayed 7 and the battle's command menu came
back. The story's removals (Drop, shop, 01:DBD1) stay original.

## Unit ids from 128 up (found for the packs' units 128 to 254)

The original's units are 0 to 104, so its code may treat a unit id as seven bits. How each place that takes a unit id
from a record (`+01`, `+1C`, the side records' `+01` and `+20`) uses it, from the listing (certainty: read; the places
marked "seen" also by the twin test, `crates/ssd-game/tests/high_unit_ids_real_rom.rs`):

| Where | What it does with the id | For an id from 128 up |
|---|---|---|
| `01:FA2A` (enemy picture's place, slots below `$60`) | `ASL A` in 8 bits, then the word `01:FD79,X` | wrong: the anchor of the unit 128 below (seen: the enemy's `+0F..+10` differ) |
| `01:F9E4` (the same for slots `$60` up) | `ASL A` in 16 bits | safe |
| `01:F983` (an enemy's piece list) | `ASL A` in 8 bits, `STZ $01` | wrong in the original; the pack's hook (`01:F99B`) reads `+01` itself |
| `01:E895` (the scouter's place, `01:E88F`) | `ASL A` in 8 bits, then `01:E918,X` or `01:E9BE,X` | wrong |
| `05:B573`, `05:B587` (`lookup_id_category` and `05:B582`, the kind table `0D:8200`; 38 callers, all with a record's `+01` or `+20`) | `AND #$7F` | wrong: the kind of the unit 128 below (seen: another attack animation) |
| `05:85E3` (side B's unit, before `05:BC5B` reads `0D:83D9`) | `AND #$7F` | wrong |
| `05:C083`, `05:95D1` (`+20`, the unit a side is drawn as) | `AND #$7F` | safe for a pack's unit: `+20` holds its `sprite_like` |
| `05:9B21`, `05:C349`, `05:CA12`, `05:8C24` | bit 7 of `+20` is a flag | safe for the same reason |
| `1D:85D1` (a side's portrait) | `AND #$7F` of `+20` | safe; a face of the pack's own is asked for by the whole `+01` |
| `01:D0F4`, `01:D102`, `01:D110` (a message's name slots) | the index doubled in 8 bits | wrong |
| `03:875C`, `01:BC53` (command list, name) | doubled in 16 bits | safe |
| `01:F732`, `1D:8C33` (unit rows) | times 14 by the multiplier | safe |
| `03:8F1B`, `03:89F2`, `05:9F50`, `05:B2BE`, `01:F62C`, `01:F9C8`, `01:FA5C`, `01:FBD3` | the whole byte as an index | safe |

Every place marked wrong has a hook of the packs that gives a pack's unit its whole id. The original's units never
reach them with bit 7 set.

The main loop's idle wait (`00:80CE`) draws random numbers until the frame's end: how many depends on how long the
frame's work took, so two runs whose code takes different times get different random numbers even with the same input.
The work of the record builder (`01:F719`) does: it turns the BP of the row at the unit id into decimal digits before the
pack's row replaces it, and the rows past the original's table differ by id. A test that compares two runs leaves those
draws out.

Frieza's last form (unit `56`) is drawn right only in the first slot of a formation (the centre). As the second unit of
a group of two it is not drawn; as the second unit of a group of three (the left end, slot 3) it stands at the top of
the screen, cut off (seen with the original's unit in a pack group, `[4, 56]` and `[4, 56, 4]`). A unit that borrows its
picture has the same limit.

## How to see it again

These were made with a throwaway patch of `xtask shots` (not committed; see the plan's task 0): a list of *patch points* ("at
bank:address, once, write or scale these WRAM bytes, optionally set the carry or return from the routine") applied while a
replay plays one CPU cycle at a time. Without it the same facts are seen with what exists:

    xtask disasm 05:B7FC                       # the damage routine (use --m8 --x16)
    xtask shots battle --frames 5119 --peek 0x7E14CF,0x7E14CD,0x7E14C2,0x7E1400
    xtask shots battle --upto 5600 --watch 0x7E1443,0x7E14CF --watch-from 5000   # which pc writes the enemy HP and the damage
    xtask shots secret-raditz.ssdreplay --upto 5200 --watch 0x7E1403,0x7E14CF --watch-from 3300

`--watch ... --watch-from` prints the program counter after each write: 05:B9B5 stores the damage, 05:BE0A subtracts it from
the HP, 1D:8C5A adds the EXP, 05:8FD2 adds it to a record.

## The cheat block, the battle wrappers and the scripted-loss gate (M5, task 1)

**The block.** The cheats keep their settings in 32 bytes of work RAM at `$7F:FF00` (`ssd_game::cheats::BLOCK`). Bytes
`+00` to `+09` are a num/den pair per battle setting, in this order: damage dealt, defence, EXP, enemy power, enemies
per battle (a multiplier of `num / den`, so x1/2 is `1, 2`). `+0A` is the scripted-loss gate and `+0B` the
random-encounter mark that `02:D34A` sets and `01:F692` clears. `+0C` to `+0F` are the marker `SSDc`: the power-on
fill of work RAM is random, and the wrappers trust a block only with the marker (a block without it is neutral).

**Where it lives.** The block was chosen from a scan of the 28 reference replays (every CPU write, and every change of
work RAM at a frame boundary, WMDATA included). `$7F:F001` to `$7F:FFFF` is never written. The first choice,
`$7E:1F00`, is cleared by the game as it boots, so a write before boot is lost. It is written at a frame after boot
(frame 300 of a replay) and survives the Continue of a save (checked on `secret-nail-porunga`) and the battle. It lies
outside the save image (`$7E:2800` onwards).

**The wrappers.** Each battle wrapper runs the original code it wraps (`Ctx::call_original`) and changes only what its
cheat asks for, so a neutral block is the identity: a standalone battle with the table installed and a neutral block
gives the original's first hits (19, 15 and 6) on the battle replay. A wrapper is gated (`mark_gated`) with no cost of
its own. On the battle replay the wrappers ran seven times with the cheats on, and none was sent back to the original
by a timing event (the window margin is 8 master cycles at a zero cost).

**Measured** on the battle replay (the Saibaman fight, from power-on): the first hit 19, the EXP award 9, the enemy HP
55 and BP 326, one enemy. With damage x2 the hit is 38 and the enemy's HP falls to 17. With EXP x3 the award is 27.
With enemy power x2 the HP is 110 and the BP 652. With enemies x2 the battle has two enemies.

**The gate's states.** The mode byte `$24` of a battle is not only 2 and 4: a battle passes through `$82`, `$84`
and `$8C` (the flag bit `$80` set) and `$0C` (one frame between the two phases of the Nail fight, at frame 5285 of
`secret-nail-porunga`), and it returns to the map (`$00`) when it is over (frame 6556). The gate therefore goes armed
(set by the group pick `01:F692` for a scripted group), in battle (the first battle state), and off on the map. An
earlier gate that came off on the first non-battle frame came off in the middle of the Nail fight (frame 4104, a
state `$8C`), and the cheats then applied to the rest of it.

**Group spike** (`cargo run --release -p xtask -- cheat-spike`): every `secret-*` replay played in Classic and with the
extreme battle cheats (damage x10, defence x10, EXP x10, enemy power x5, enemies x3), from power-on, with the gate on
the scripted groups.

**Verdicts** (the spike above, the scripted groups of the plan, `secret-*` replays, from power-on; "finished" is a
battle that leaves the battle states before the replay ends):

| Group | Scripted fight | Replays | Classic | Extreme cheats | Verdict |
|---|---|---|---|---|---|
| `$57` | Nail alone against Frieza | `secret-nail-porunga` | finished, frames 3755 to 6556, map 11 to the next map | gate on: the same battle, the same frames, the same end | **in SCRIPTED_LOSS** (the loss is the story) |
| `$05` | Raditz | `secret-raditz` | not finished in the replay | not finished in the replay | no break shown; cheats apply (unproven: the fight runs past the replay) |
| `$38` (`$39`) | Zarbon | `secret-zarbon-vegeta-joins` | not finished in the replay | not finished in the replay | no break shown; cheats apply (`$39` is played by no replay) |
| `$51` | Ginyu | `secret-ginyu-goku-duel` | not finished in the replay | not finished in the replay (map 16 in both) | no break shown; cheats apply (unproven) |
| `$56` | final Frieza | `secret-ending-normal`, `-super-vegeta`, `secret-ssj-frieza` | the ending (map 24, mode `$11`) at 4575 and 5005 | the ending in both, at 5613 and 5077 | no break shown; cheats apply |
| `$53` | Frieza's first form (not on the plan's list) | `secret-piccolo-returns` | finished at 7659 | finished at 8349 (the replay ends in mode 3 in Classic, in mode 8 with the cheats) | no break; cheats apply (explained: the recording's presses are out of step, not the story; see below) |

The `$57` row is the one that needed the gate: the first gate, which came off on the first non-battle state, came
off in the middle of the fight (frame 4104), and the cheats then changed the fight (see above). The gate now stays
through every battle state and comes off on the map.

The `$53` row was a false alarm, found by reading the "end mode" column right. It is the mode byte at the *end of the
replay*, not the mode a battle leaves: in both runs the battle ends the same way (`$82` fade, then mode 8, the
victory state, then the map, a fade, and mode 3 for the scene). The recording's presses were made for the Classic fight,
so with the cheats the fight is won at another frame (damage x10 and enemy power x5 together: 8349 against 7659), and
the recording ends in the middle of the post-battle script (mode 8) instead of at its scene (mode 3, 690 frames
later in the cheat run). Played on with the same presses shifted by the 690 frames (`cheat-spike` prints this as
"continued from the cheat run's end of the fight"), the extreme cheats reach the same mode sequence, the same map and the same party as
Classic (Piccolo, Tien, Yamcha, Chiaotzu): the story does not expect a loss and the cheats do not break it, so the
group is not gated. Single cheats on the same recording: damage x10 (ends 7194), defence x10 (7656), EXP x10 (7659) and the
Easy preset (5176) all continue to the same state; enemy power x2 (Hard) and x5 end in mode 13 (not the victory path; taken to be a lost fight), because the
recorded presses do not win against stronger enemies; a player who wins the fight gets the same continuation.

### Identity verdicts of three secret replays (found 2026-10-15)

`verify-replays --cheats-identity` reported DIVERGED on `secret-king-kai-planet`, `secret-piccolo-snake-way` and
`secret-dodoria`. None of it was the cheats: the same three diverged without `--cheats-identity` in the non-recomp
build (Rust hooks), and with all hooks on the original (`--hooks original`, with or without the wrappers) all three
were green.
- King Kai planet and Snake Way: `update_travel_and_follow` declared one cost for a call whose real cost is 6 master
  cycles lower when bit 1 of `$01E7` is set (see `docs/re/routines/update_travel_and_follow.md`). The hooked machine
  arrived 6 cycles late at the next event. Fixed in the routine's cost.
- Dodoria: the recording ends inside `fill_bank7f_pattern` (a 2-million-cycle call, about 6 frames, with the NMI off).
  A stops on the last recorded frame, still inside the original's run of it, and B, whose Rust version of the call is
  atomic, ends 5 frames later. That is the lockstep's tail window, not a routine difference; the last window of a
  replay now accepts B past the end (the NMIs are still compared).
Non-recomp runs of these replays end UNVERIFIED (routines called but never run in Rust), as for most replays.

## A turn's start and the commands menu (found for the attack rules `charge` and `hp_cost`)

- **Loading the actor** (`05:AD9D`, from `05:8580`): the actor's record goes to its side record, then the target is read
  from `+18` (low three bits) and the defender is loaded: `05:ADBD` (party) and `05:AE33` (enemy) are between the two.
- **A turn without a move** (`05:87B8` on) is chosen by the battle message just said (`$14E4`): 85, "can't move", sets
  `$14C7` bit 3 (so the move's end takes no KI) and goes to its own phase, which says `$14E4` again.
- **The message's names** (`05:93A9`): `$1640` the actor, `$1642` the other side's fighter, `$1644` the actor's move.
- **The commands menu** (`01:9C4A`): with the card taken (its slot at `$0C39`, the member's offset in `X`), a card of
  symbol 5 opens the list of moves (menu step `$0D68` 5), a card of the member's class or 7 goes to step 9 (the attack on
  all), any other to the choice of a target; `01:9D10` is the choice made. The first entry of the list is slot 1.
