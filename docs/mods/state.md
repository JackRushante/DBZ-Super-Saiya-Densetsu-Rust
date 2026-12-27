# The mod state: wide BP, wide levels and the extended flags

A data pack can keep state that the save image does not hold: a set of extended flags for its scripts, and a battle power
(BP) wider than the game's 24 bits. Both live in work RAM outside the save image. Each save slot keeps its mod state in
a sidecar file beside the saves, `ssd.mods`, and a replay carries it as an application event. The game's own data does
not change: with no state, every route below is the original's.

## The extended flags

- 2048 flags in 256 bytes at `$7F:FD00`. They are valid only with the marker `SSDf` at `$7F:FCFC`. Without the marker
  every flag reads clear, and the first set writes the marker and clears the bytes.
- The scene language sets, clears and tests them with `flagx.set <n>`, `flagx.clear <n>` and `flagx.if <n>, <label>`
  (opcodes `$33` to `$35`). `flagx.if` jumps when the flag is set. The other extension commands of the scene language
  (`$36` to `$3B`, and `$40` to `$45`) are in `scenes.md`.
- A scene still on screen (`scenes.md`, "Scene stills") keeps 10 bytes at `$7F:F9F0`: the marker `SSDi`, the still's
  id, its pan, whether it is fading out, its fade level (0 to 30) and the frames of its pan (16 bits). The Enhanced
  picture draws the still from them. No save keeps them: they last no longer than the scene.
- The interludes of a story battle (`scenes.md`, "Interludes") keep 45 bytes at `$7F:F990`: the marker `SSDb`, the rounds
  over, the entries due and played (a bit each), six entries of 4 bytes (scene, trigger and its two numbers), the entry
  playing, its script offset, wait, step and page, the battle's message countdown and string kept while it plays, the end
  it gave and the theme it set. Only `battle.interlude` writes the marker, and the battle in progress (`$7F:F980`, `SSDl`)
  must be a story battle, so a battle without interludes reads none of it. No save keeps them: they end with the battle.

## The mod state block

The block is 256 bytes at `$7F:FB00`, valid only with the marker `SSDm` at `$7F:FAFC`. Without the marker the whole
block reads as zero, whatever its bytes are, because work RAM starts with random fill.

| Offset | Holds |
|---|---|
| `+00` to `+11` | the high 16 bits of the wide BP of the 9 party records (2 bytes each; party slot `i` at `+2i`) |
| `+12` to `+1B` | the same for the 5 enemy records (enemy slot `j` at `+12 + 2j`) |
| `+1C` to `+1F` | the same for the side records `$7E:1400` (side A) and `$7E:1440` (side B) |
| `+20` to `+37` | the high 16 bits of the BP snapshot `$7E:4C00 + 3 * id`, for characters 0 to 11 (2 bytes each) |
| `+38` to `+3B` | the marker `SSDc` of a completed game, until the driver reports it; not saved |
| `+3C` to `+3F` | the marker `SSDh` of a chapter's end (`chapter.end`), until the driver reports it; not saved |
| `+40` to `+49` | scratch of the battle hooks, zeroed when a state is applied; no save keeps it |
| `+4A` to `+4F` | free, zero |
| `+50` to `+55` | the kind of the battle (`enemy_scaling`): the marker `SSDe`, the pending mark and the kind |
| `+56` and `+57` | the thin air and the levels of the ladder's trial under way (`trials.md`), read only during one; not saved |
| `+58` to `+5D` | the member pick of `party_boosts` (the HD driver): the marker `SSDq`, the object and the row; not saved |
| `+5E`, `+5F` | the mark of the charged moves and the kind of the turn under way (`tables.md`, "Attack rules"); not saved |
| `+60` to `+87` | the wide levels (`free_progression`'s `level_cap`): the marker `SSDl`, then 12 levels of 16 bits (character `id` at `+64 + 2id`), then the EXP's bits 24 to 31 of the 12 characters (`+7C + id`). Its own marker, like the kind's, valid whether or not the block is live |
| `+88` to `+8B` | the forms ([forms.md](forms.md)): a form's turn under way (`F` and the row plus one, `+88`), and the form `saiyan.next` asked for (`A` and the row plus one, `+8A`); not saved |
| `+8C` to `+8F` | the last two of the seven entries of the charged moves (`+E6`) |
| `+90` to `+9F` | the unit each Super Saiyan had before he transformed (`super_saiyan_card`): the marker `SSDu`, then the unit plus one of the 12 characters (0: none); its own marker; not saved |
| `+A0` to `+A3` | the marker `SSDk`: `chapter.end` has marked the end and waits one frame for the report; not saved |
| `+C0` to `+CB` | the trial under way (`gravity.md`, `trials.md`): the marker `SSDg`, the phase, the row, the level, HP and EXP of the enemies, and the selector's drawn mark; not saved |
| `+CC` to `+D9` | the marker `SSDa`, then the high 16 bits of the 5 enemy records the split-party scenes keep aside (`$7E:2B00`, enemy slot `j` at `+D0 + 2j`); its own marker |
| `+AA` to `+AE` | the base of the battle under way (`enemy_scaling` with `base = "weakest"`): the marker `SW`, the player's number, and the base in sixths of a level plus 30 (2 bytes; `$FFFF`: no fighter); written when the enemy records are built; not saved |
| `+DA` to `+DF` | the player's choices the battle hooks read (`ssd_game::mods::choices`): the marker `SSDo`, then a byte: bit 0 the Difficulty page says Original for the enemies' levels ([free-progression.md](free-progression.md), "Turning the scaling off"), bit 1 the battle under way was built that way, bit 2 Zeni from battles is on, bit 3 Quick win is on, bit 4 the cheat Always drop is on, bit 5 the battle under way is being won at once, bit 6 the cheat Cards on map is on, bit 7 the records being built are of the battle under way; then a byte with the number of the Enemy levels row (0: the pack's own). Its own marker; not saved |
| `+E6` to `+EF` | who is charging a move: seven entries of two bytes (the fighter and the target, then the move), the first five here and two at `+8C`; not saved |
| `+F2` to `+FF` | the party of the moment (`scenes.md`, "The party of the moment"): the marker `SSDp`, the character ids of the party put aside in its order (`+F6` to `+FE`, `$FF` past the last; all `$FF`: no party aside), and the guest of the next battle of chosen fighters (`+FF`, the unit plus one; 0: none). Its own marker; the sidecar keeps the party aside, not the guest |
| the rest from `+A4` | other users (`ssd_game::mods::state`) or free |

The extended flags are not copied into the block: they already sit at `$7F:FD00`, and the sidecar keeps them.

## Wide BP

A battle power is 40 bits. The record keeps the low 24 bits at `+07..+09`, which every routine reads as before; the high
16 bits are in the block. A record without a high part is an ordinary 24-bit BP.

The routines that keep the high part consistent are:

- **Damage** (`05:B804` to `05:B8DC`): when a side has a high part, both sides are shifted right by one common amount until
  the larger, with its class bonus, fits 24 bits. The body computes the damage from the shifted pair, which keeps the ratio
  up to rounding, and the original low parts go back into the records after the last read of the BP.
- **Comparisons** (`05:B740`, the stronger side of the hit and counter-attack chances, and `05:BA04`): shifted the same
  way while the two routines load the sides.
- **Snapshot** (`01:FE4B` and `01:FE7E`): the high parts are saved with the 24-bit snapshot and restored with it.
- **A chapter's party**: a `join` in a pack's scene gives the member's slot the high part of its character's snapshot, and
  a level's BP carries into the slot's high part, see "Levels and forms" below.
- **Battle of chosen fighters** (`battle.with`): a fighter who is not in the party takes the high part of its snapshot,
  and its high part after the battle goes back there.
- **The party of the moment** (`party.set`, `party.back`): the records of the party go to the roster and the chosen ones
  come from it, each high part through its character's snapshot, as with a `leave` and a `join`. A guest of `battle.guest`
  has none.
- **Records that move slot**: the high part of a party record goes with it when the game drops the knocked-out members
  and moves the others up (`03:EF29`, at a battle's start and between its rounds) and when the Order screen puts the
  party in a new order (`01:9430`).
- **Records that leave a slot or come into one** (`ssd_game::mods::bp_roster`): a character who is not in a slot keeps
  his high part in his snapshot's part. It is written when his record goes to the roster (`03:E42A`: every chapter
  set-up, save, gravity trial, split and removal) and read when a record comes into a slot: from the roster
  (`03:E48F`), from a kept party of the split-party scenes (`03:B8E5`, `03:E2A7`, `03:E39B`) or when the members below
  one who leaves move up (`03:CFB9`). A record built anew (`03:B203`, the temporary fighters at `03:BCED`) and the BP
  effect `$35` sets for Piccolo (`03:C5AE`) have no high part.
- **Enemies kept aside** (`ssd_game::mods::bp_roster`): the split-party scenes copy the enemy records aside (`$7E:2B00`,
  part of the save image) and back; their high parts go to `+D0` and come back with them (`03:E2A1`, `03:E255`, `03:BA52`
  aside; `03:E395`, `03:E20D`, `03:D650` back).
- **A save**: the party's list leaves out a member who is knocked out, so the saved state holds the party's high parts
  in the order a load puts the records (`state::capture`).
- **Side copies**: the high part follows a record's copy to and from a battle side (`05:AE81`, `05:AE16`, `05:9D5B`
  and `05:9D79`, through their ends).
- **Kaioken boost** (`05:AB60`): the boost is computed in 40 bits, `BP + BP * m / 2`, and the pre-boost high part is kept
  for the two restores: the one at the end of the boost by KI (`05:9D3D`) and the stop (`01:9FE0`).

- **BP objects and the level wish** (`01:DF87`, `01:E4AB`, `01:E4BE`, `01:E568`): King Kai's and Guru's objects boost the
  whole BP, and the wish's sums into the record and into the snapshot carry into the high parts.

- **Levels and forms.** A level's BP carries past 24 bits wherever a level is given: in the original's level-up check
  (`00:8A22`) and raise (`03:8570`), and in the ones that replace them for the members `ssd_game::mods::levels` levels,
  which add in 40 bits. The builder of a form (`03:85F0`) assigns the 24 bits of its row (`03:862F`): with the level cap the
  hook then writes the whole BP of the form (`free-progression.md`, "The forms and the story's gifts"), and without it a
  character already past 24 bits keeps the larger of his own and the row's.

The form changes of a battle and the power-up are in `free-progression.md`, "HP and KI of 16 bits".

The readers that show a BP:

- The Enhanced Status screen shows the full value (24 bits of the record and the high part of the block, `MenuProbe`), and the level
  from the wide level.
- The battle's screens show the full value too: see "Wide numbers on the battle screens" below.

No pack row can give a wide BP yet: the pack's `bp` field is 24 bits (0 to 16777215). A wide BP comes from the state.

## Wide levels

A level above 99 does not fit the record's byte (`+02`), which every routine of the game reads. With the pack parameter `level_cap`
(`free-progression.md`, "The level cap"), or a `[[character]]` or cast slot whose cap is past 100 (`tables.md`), a character's
level is a 16-bit **wide level** kept in the block, the record's byte saturates
at 99, and the EXP, which is 24 bits in the record, has its bits 24 to 31 in the block. The wide level counts only while
`min(wide, 99)` equals the record's byte. The BP of such a character is the wide BP above. The hooks of the level-up check and of the
raise (`ssd_game::mods::levels`) keep the three consistent; the readers that show a level read the wide one where they have it.

## Wide numbers in the original's screens

The original's number printers hold a BP of seven digits (the first cell holds the millions, so from 10,000,000 on it is a
letter), a HP or KI of four and a level of two. The hooks of `ssd_game::mods::wide_numbers` (Enhanced only, `Patch`) draw
longer numbers in the game's own tiles. They write nothing for a number the original draws by itself, so such a screen is the
original's, tile for tile. A BP is theirs past 9,999,999, or from 1,000 on with the pack's `level_cap`; it is written as
`ssd_menus::numbers::bp_text` has it. A number longer than its field keeps its last characters on the original's line and puts
the leading ones on the line above (the party list shortens it instead).

| Screen | Key | What is drawn |
|---|---|---|
| HUD of an attack, side A and B | `1D:848F`, `1D:852C` | seven cells on the BP's line, the rest above ("52," over "482,334"); what a longer BP left above is blanked |
| command window, BP | `01:C03F` | from the original's cell up to nine characters, further left past that, with the "BP" label moved two cells |
| command window, HP and KI | `01:9A8E` | past four digits, "current/maximum" while it fits nine cells, else the maximum on the line below |
| command window, level | `01:BFA8` (not for the calls that enter it at `01:BF98` with another number) | a level past 99 in three digits on the line under the level's own (the card's frame covers a third cell there) |
| enemy list, BP | `01:C064` | eight cells, else seven and the rest above |
| windows' HP and KI (enemy list, item effect) | `01:BFBA`, `01:EE80` | five digits; in the enemy list HP starts a cell earlier and KI takes the blank line above |
| party list (HP, KI, BP a line) | `01:AA72`, `01:AA85`, `01:AC35` | with a five-digit HP or KI the KI moves a cell right. The BP stays on the member's line, inside the window: it ends at the window's last inner column, and when it does not fit the cells left it is shortened ("164.5M", "1.8B"; under a million, its digits without separators) |
| panel of one member (item effect) | `01:8DA5`, `01:EEFF` and the level's and BP's keys | a KI and maximum past eight characters take two lines; a BP past seven keeps the rest above; the current HP and the KI are cleared before they are written; a five-digit HP starts a cell earlier and the side brackets of the symbol's card go; with a five-digit HP or a KI from 1,000 on, the list behind takes two lines a member (HP above, KI on the name's line), left of the panel (`01:8D87`, `01:8DD6`) |
| member's block of the Status grid and page | `01:91C8` | with a HP or KI of five digits or a BP past seven characters: HP and its maximum on the two lines below the label, the KI without its maximum, the BP as the number up to seven digits, then in millions ("25.7M"), from a thousand millions on as `bp_text` |
| EXP screen | `01:A898` | the EXP with its high byte, ending where the original's does |
| messages (damage, EXP won and the rest) | `1C:8044` | all the digits, past seven |
| the level-up message | `05:8FA0`, `05:8E5E` (a gravity trial) | the wide level (the Porunga card's message is the level cap's own, `free-progression.md`) |

The arithmetic that goes with these numbers is `free-progression.md`, "HP and KI of 16 bits" and "The BP past 24 bits".

The keys are stops of the recompiler, so a recompiled build is regenerated after this change.

## The sidecar `ssd.mods`

- One file beside the saves, per save slot. Each entry is keyed by the slot and by the slot's checksum word, as the cheats'
  sidecar is (`ssd.cheats`): a save whose checksum changed has no entry.
- The file's first field is its version (4: the party put aside; files of the versions 1 to 3 are read, with none). It is encoded with bincode, little endian, as the cheats file is.
- An entry keeps the 256 bytes of the extended flags when their marker was in work RAM at the save, the 56 bytes of
  the block's high parts when the block's marker was there (66 with those of the enemies kept aside, when one is not zero), the 36 bytes of the wide levels (`+64` to `+87`) when theirs was, the 7 bytes of the door's return point while one is
  kept, and the 9 ids of the party put aside while a party of the moment plays (`+F6` to `+FE`). A save
  with none keeps no entry. A replay's state event with only the first two parts is read as before.
- A missing file is an empty sidecar: a save made before the file existed loads with no state. A file of another version,
  or damaged bytes, is refused.

## Replays

The state of a run is carried by the application event with tag `4` (the next free one after the bag's `1`, the cheats'
`2` and the spawner's `3`). Its payload is the state's own bytes. Playing the event writes the state into work RAM as the
run did, so a replay of a loaded save plays with the same flags and high parts.

## The save editor

The save editor (title screen, `docs/re/data/save-format.md`, "What the save editor writes") sets a BP of at most 9 999 999. When it edits
the level or the BP of a member it drops that member's high part (the party slot's, and the snapshot's of its character) from the slot's
entry of `ssd.mods`, and re-keys the entry to the slot's new checksum word with the rest of the state. With a pack whose `level_cap` is
set it sets a BP of up to 9 999 999 999, and writes the member's wide BP high part (the party slot's, or the snapshot's for a
member who is not in the party), wide level and EXP high byte (`levels`) in place of dropping them.

## Limits

- The damage shift keeps the larger side within 24 bits with its class bonus. A side much smaller than the other shifts
  to zero, and its damage then rounds to the limit of the damage word (`0xFFFFFF`).
- The wide BP is set only through the state in this part of the work. A pack row field for a wide BP is not defined.
- The save editor reads and writes the wide levels only with a pack whose `level_cap` is set (`free-progression.md`, "The displays").
- The original never writes the block, Zarbon's change of form included (the scan below, and
  `zarbon_wide_bp_real_rom`). Whoever switches it on by hand writes all 56 bytes of the high parts, the BP snapshot's
  too: a part left at the power-on fill reaches the party at the battle's end.
- The enemy records' high parts belong to the battle being built: the builder's hook (`01:F7F1`) writes all five, zero
  for a battle the scaling leaves alone.
- Work RAM outside the marked ranges is not touched: the reference replays never write `$7F:FAFC` to `$7F:FBFF` or
  `$7F:FCFC` to `$7F:FDFF`, which the replay-write scan checks.
