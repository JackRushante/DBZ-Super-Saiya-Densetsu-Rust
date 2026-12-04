# Field tiles for pack maps: limits and design (E1)

What a pack field map can load beyond the game's metatiles, measured for the Androids chapter. It builds on `maps.md`
(sections 3 to 5) and `graphics.md` ("The field map"). Addresses are `bank:address` (LoROM).

Tags: **SEEN** = code read at the address, a count over the ROM, or a headless run. **TRIED** = done in a temporary
pack with temporary hooks (not kept). **INFERRED** = not exercised.

## Result

New field tiles work, with the desktop SNES picture and the HD picture. TRIED: a 2 x 2 pack map with four new 8x8
tiles and two new metatiles (a wall and a floor). The leader walked across the floor and stopped at the wall, the new
tiles showed in the SNES picture, and the pack's HD map art was drawn over the whole 1488 x 956 view.

It took three hooks (the metatile table pointer, the tile upload, the wall byte) and two fixes in `ssd-hd` (below).

**One defect exists today:** a pack map that uses any new block (`$78` and up), even one made only of the game's
metatiles, gets no HD map art and no wide picture (TRIED on the unchanged code: the frame stays bordered, with the
SNES tiles enlarged). The story pack's current map uses no new block.

## Tiles and VRAM

| What | Value |
|---|---|
| field tile set `08:8D4C` (LZ), loaded to VRAM words `$3000-$4AFF` | 432 tiles of 4 bits (SEEN) |
| free after it, `$4B00-$4FFF` | 1280 words = 80 tiles; the corner faces start at `$5000` (SEEN) |
| one field tile set, replaced as a whole | 512 tiles, `$3000-$4FFF` (16 KiB) (INFERRED from the two rows above; the spike filled 4 tiles at `$4B00`) |
| tiles the metatiles of the 120 blocks name | 404 of the 432 (SEEN) |
| distinct tiles of one original map | 97 (map 34), 289 (map 5), 300 (map 0), 334 (map 9), at most 339 (maps 11 and 20 to 23) (SEEN) |

Evidence for the free area (SEEN, a temporary test that compared VRAM from frame to frame):

- Runs: the scripts `battle`, `wander`, `menus`, `landing` and `story-1`, and a chapter session started on each of the
  maps 0 to 31 that walks and presses A, B, X and Y (several sessions leave the field early; 20 and 21 at once).
- Between two consecutive field frames (field modes, no fade request in `$0716`) `$4B00-$4FFF` never changed.
- It is all zeros in the chapter sessions with no other load. After a battle it holds the battle's leftovers (in the
  scripts, up to all 1280 words). The sessions of maps 12, 17 and 26 went through a second load and then held 107
  nonzero words there (source not identified), unchanged on the field.
- No small, repeated upload to the field set was seen. Each change was thousands of words at once (some with a few
  dozen more on the next frame), which reads as a load, not as tile animation (INFERRED).
- All 12 battles of `wander` and `story-1` that returned to the field passed `00:8C84` (just after the field's tile
  upload) again before the field came back. An upload hooked there is restored after a battle.

Not covered: every scene of the game, and the story transitions of bank 4, one of which (`04:9BA5`) loads the field
tile set through another loader. A pack map is reached by `gomap`, a battle's return or a load, which use mode 0.

A tilemap word has 10 tile bits, so VRAM, not the format, sets the limit: tile 512 would be at `$5000`.

## Metatiles

- A metatile is four tilemap words, high byte first. Number `n` is at table offset `(n / 16) * $80 + (n % 16) * 4`;
  the lower two words are `$40` further on (SEEN, `06:F111-F142`).
- The field table is `09:EFB0`: 21 rows, numbers 0 to 335. The blocks use 315 numbers, the highest is 324 (SEEN).
- The table's address is a 24-bit pointer in work RAM, `$0707-$0709`, written from constants at `00:8C28` (and
  `04:9BF8`) before the map header lookup `00:8E26`. A pack map's header hook may point it at another table (TRIED:
  a copy of the original table plus one row, in bank `$3F` of the image). An original map gets the constant again.
- The whole table must be inside one bank (`$8000-$FFFF`). The cell mask `$3FDE` allows 4096 numbers, which is exactly
  one bank.
- A block cell holds `(n / 16) * $40 + (n % 16) * 2`. `BlockDef::from_metatiles` already takes numbers up to 4095, so
  block definitions need no new format.
- No metatile of the original sets the tilemap priority bit (0 of 1260 quarters); 93 quarters are flipped (SEEN). A
  priority tile over the walking figure (a roof, a tree top) was **not tried**.

## Collision and ground

Two tables, both outside the map data (SEEN):

| Table | Read at | Index | Holds |
|---|---|---|---|
| walk attribute, field `06:E035` | `01:84B4` | cell word + 1 (right half) + `$20` (lower half) | one byte per metatile **quarter** |
| ground, `01:86D8` | `01:8460` | the metatile number | one byte per metatile |

- Walk attribute: the values are those of `maps.md`, section 5. The field table is `$540` bytes (336 metatiles); the
  town table follows it, so a new number reads town bytes. Over the 315 metatiles in use, by quarter: `00` (free) 386,
  `01` (wall, flown over) 468, `02` (wall in flight too) 362, `10` (exit) 12, `40` 16, `80` to `85` (partial shapes)
  16. 102 metatiles mix values, so the data must stay per quarter.
- TRIED: a hook at `01:84BE` (just after both table loads) that replaces the byte for a pack metatile. The final hook
  must index with X (the quarter), not with `$0736` (the cell word).
- Ground: the values over the metatiles in use are 1 (50), 2 (130) and 3 (135). The code treats 1 apart: it sets bit 2
  of `$01E7` (shallow water or a step effect, INFERRED). Another value, times 4, goes to `$05`, which the code near
  `01:8200` subtracts from a vertical position (INFERRED). A new number reads past the original entries, so a pack
  metatile needs its own byte too. This table was **not hooked** in the spike; a hook at `01:8464` (the store of the
  byte just read, X = the number) is the place.

## Palettes

- BG2 uses the background rows 2 to 5 only: 4 rows of 15 colours and a transparent one (SEEN: the metatile quarters
  name row 2 594 times, row 5 398, row 4 236, row 3 32). Rows 0 and 1 are the window layer's, 6 and 7 the faces'.
- They are 128 bytes of BGR15, copied to the shadow `$0240-$02BF` by `00:88AE` from the map's pointer in `06:F876`.
  A pack palette is a hook after that copy, or a redirected pointer (INFERRED, **not tried**; today `palette_like`).
- **The game animates row 4: `06:EBC1` (SEEN).** The routine is called every frame (from `00:8D09`, `00:9790`, `00:9981`,
  `00:99D2`, `00:9B0C` and two places of bank 4). It returns at once on a town screen (`$01A1` bit 7), unless `$4F & 7`
  is 0 (one frame in 8), and on a map whose music byte `$01E7` has bit 7 set. Otherwise it copies **a whole row of 16 colours**
  (32 bytes) to the shadow `$0280-$029F`: four frames at `0C:D140`, `D1C0`, `D1E0`, `D1C0` (chosen by `$4F >> 2`), plus
  `$0100` when `$01E7` bit 0 is set (so the maps `9`, `16` and `24`, music byte 1, use the second set, and `0`, `1`, `5`,
  music byte 0 or 2, the first). Colours 1, 11 and 12 are those that differ between the frames; the rest of the row is
  rewritten with the same values. The maps with bit 7 clear are `0, 1, 5, 7, 9, 11, 16, 18, 20, 22 to 25` and `47`.
  A pack map copies `$01E7` from the music byte of its `music_like` map, so a pack map with a set and `music_like = 5`
  would have **all of its row 4 replaced** every 8 frames. Decision: a map with a set turns the routine off (the hook at
  `06:EBC1` returns), so the set owns the 15 colours of row 4 and no colour is reserved. A map without a set keeps it.
  Real-ROM test: row 4 of a set map stays as built for 160 frames, and changes on the original's map 5.
- A battle's background and the corner faces' palette stay those of `palette_like`. The background's colours go to the
  rows 4 and 5 through the same copy loop (`00:88C5`, entered with `X = $00FE` in place of the field's `$00BE`), so a hook
  at the loop's end tells the two apart by `X` (`$003E` after the field's copy).

## Block limits

The documented limit of 136 new blocks cannot be reached: grid and definitions are one file in one bank. With the grid
padded to 256 bytes, a map of up to 256 cells holds **at most 63 new blocks** (SEEN, the check in `ssd_mod::build`).
A 10 x 9 town made only of new art may need up to 90 different blocks. M2 should store the definitions in chunks (one
file for each 63 or fewer); the block word names a bank for each block, so the game needs no further change.

## The HD route

How it works today: `[[map_art]]` gives pictures of the whole map at 4x (1024 x 1024 per block). `ssd_hd` finds the
layer by its size, grid pointer and metatile pointer, and takes each BG2 pixel from the picture at its world position.
It does not care which tiles are under it. So **new tiles need no new HD drawing code**. Two fixes are needed (both
TRIED; without them there is no HD art):

1. `ssd_hd::world::FieldMap::tile_word` reads `06:F1EE + 2 * id` for every block. For `$78` and up that is past the
   table, in the map header words (the first one gives a definition outside the ROM, so cell 0). The lookup then
   disagrees with VRAM and the frame is not taken as the field. The fix is the rule of `definition_word` in
   `ssd-game/src/mods/maps.rs`: definitions follow the grid, padded to 256, 512 bytes each. No original block is
   `$78` or more, so original maps are not affected. Both sides should share one function in `ssd-mod` (with chunks,
   it must follow them).
2. `Overlay::of_pack` writes the constant `09:EFB0` as the layer's metatile table. A map with its own table never
   matches it. `ssd_mod::MapArt` must carry the table's address.

Fix 2 is done: `ssd_mod::MapArt` carries the table's address (`metatiles`) and `Overlay::of_pack` writes it. The
composing tool is `mod-map-art --composed` (`docs/mods/art.md`).

For the art itself, keep the whole-map pictures and **compose them offline** (`mod-map-art`) from the HD pictures of
the pack's stamps. It costs pack size (a repeated block is stored again) and no runtime work, on desktop and Android
alike. Drawing blocks at run time is only worth it if pack size becomes a problem. The HD art has no `source` picture,
so it follows the screen's fades but not a palette cycle: HD water does not move.

## Proposed pack format

The author draws **stamps** (a rectangle of 16 x 16 pixel cells: a pavement, a wall, a house front); the tool and the
image builder deal with tiles, numbers and tables.

```toml
# pack.toml
[[field_set]]
id = "city"
file = "tiles/city.toml"
```

```toml
# tiles/city.toml
palette = "city.pal.toml"          # rows 2 to 5, 16 BGR15 words each

[[stamp]]
name = "wall"
picture = "wall.png"               # indexed, 16 px a cell, our own art, at 1x
hd = "wall@4x.png"                 # 64 px a cell, used by mod-map-art
row = 2                            # palette row: one number, or one per 8x8 quarter
walk = ["wall wall", "free free"]  # one string per row of quarters: free, wall, high_wall, shape0..shape5
ground = "plain"                   # plain (2), raised (3), water (1); one value, or one per cell
```

A map names its set with the map property `field_set = "city"`. Its second tileset keeps the `metatiles` strings, in
which an entry is an original number (`0` to `335`) or `stamp:cell` (`wall:0`). `mod-tileset` writes a picture of the
set so blocks can be painted in Tiled.

At load, for each set, the image builder:

1. takes the metatiles used by the blocks (original and new) of every map that names the set;
2. gathers their tiles: originals copied from the player's ROM (nothing of the ROM is in the pack), new ones cut from
   the stamps; equal tiles and mirrored tiles are stored once;
3. renumbers them into at most **512 tiles** and writes the set (raw, up to 16 KiB, no LZ encoder needed);
4. writes the metatile table (the original's numbers keep their places with rewritten tile numbers, the new ones from
   336), the walk table (4 bytes a number) and the ground table (1 byte a number).

So the budget counts only what a set's maps use, not a fixed 80 tiles beside the original 432. A set shared by many
maps made of many original blocks fills up fast (one large original map alone takes up to 339).

A set that holds original blocks needs the original's colours: the tool must refuse original metatiles in a map whose
set changes the colours they use, unless the author sets `keep_original_rows` (the rows then come from
`palette_like`).

Refusals: over 512 tiles (with the count and the maps), over 4096 numbers, a table past its bank, an unknown stamp or
cell, a picture that is not a multiple of 16 or uses more than one row's colours in a quarter, a transparent pixel
(BG2 is the bottom of the field), the walk values exit (`10`) and `40` to `7F` (they belong to places a pack map does
not have), and a stamp without `hd` when the map has composed art.

Runtime hooks, all declining for a map without a set:

| Hook | Does |
|---|---|
| `00:8E26` (existing header wrapper) | writes `$0707-$0709` |
| `00:8C84` | writes the set to VRAM `$3000` through `$2115-$2119` (the screen is blanked), over the original upload |
| `01:84BE` | walk byte from the set's table at X |
| `01:8464` | ground byte from the set's table at X |
| after `00:88AE` | the set's 128 palette bytes into the shadow |

Runtime (M2, SEEN with `crates/ssd-game/tests/field_set_real_rom.rs`, a pack of a 2 x 2 map of one new block, three stamps):

- The five hooks and the cycle's (`06:EBC1`) are in `crates/ssd-game/src/mods/field_set.rs`. The table pointer is written by the
  existing header wrapper (`00:8E26`), after the game's constant (`00:8C28`, written at every load of the field, so an
  original map after a set map has the game's table again; checked: `$0707-$0709` is `09:EFB0` on map 5).
- Tiles: written at `00:8C84` with `$2115 = $80`, `$2116 = $3000` and the words to `$2118/$2119`; the VRAM address is
  left where the original upload left it (`$3000 + $89 / 2`). The item holds a 16-bit tile count first (the directory has no
  lengths), so only the set's tiles are written: 40 tiles in the test, 640 words. VRAM equals the built tiles after
  the load, after a battle's return (the scene's `battle` goes through `00:8C84` again), after a menu (`A` opens it, `B`
  closes it: the field state changes and returns), and after a `gomap` to map 5 and back; on map 5 VRAM holds the
  game's tiles (the first words differ from the set's).
- Walk: the hook index is `X`, the quarter. A fence cell (upper quarters wall, lower free) lets the leader in half a cell,
  8 pixels farther than a full wall cell, so the per-quarter table is read, not the cell's.
- Ground: `01:8460/8464` is reached only through `01:842E` from `01:81E0`, after `01:81D3` when `$4F` bit 0 or `$01BC` bit 5
  is set: the step tail of `01:80F0` (the flight encounter path). Walking and a scripted flight (`fly.to`) with `$01BC` bit
  5 forced never reached it, so the hook is written from the code and checked only by its key (the bytes at the address)
  and by the same indexing the walk uses. **Not seen running.**
- Palette: the set's 128 bytes replace `$0240-$02BF` at `00:88D4` (the `INC $0715` that ends the copy of `00:88AE`, which has one
  caller, `00:8E03`). The screen shows the set's row 3 colours.
- Save states: the set id (`ssd_mod::image::set_id`) hashes the set's files, so a changed palette or picture changes it
  (test in `image.rs`); nothing more was needed.

The set's tiles are bytes of the ROM in part, but only in the image built in memory, as the game itself holds them.
`mod-tileset` and composed previews are derived from the game: `.work/` or outside the repository only.

## Risks

1. **The 512 tiles.** Detailed art cut into tiles repeats little: a free 256 x 256 picture can take up to 1024.
   Stamps must be small and reused, and the tool must report the count early. The HD picture hides the SNES tiles, so
   the 1x art may be simple, but it must keep the shapes (it is what shows without HD map art).
2. **Palette:** 4 rows of 15 colours for everything (row 4's animation is off on a map with a set). 1x art needs quantising per row.
3. **Load paths not covered:** the story transitions of bank 4, and any scene that writes `$4B00-$4FFF` while the
   field is shown. M2 needs a real-ROM test: load, battle, return, menu, `gomap` to an original map and back.
4. **Save states** hold VRAM and work RAM, including `$0707`. A state loaded on another image would show wrong tiles;
   the set id must change with the set's data, as it does for map data.
5. **Draw order over the party** (priority tiles) is untested. Without it, nothing can pass in front of the walker.
6. **Pack size:** composed HD art is up to 90 pictures of 1024 x 1024 for a 10 x 9 map; check the zip and the phone.
7. **Other readers of the walk tables** (objects, flight): no other reader of `06:E035` or `01:86D8` was found by a
   byte search for their addresses, which does not find an indirect read.

## M2 tasks

Order: 1 first; 2 and 3 after it; 4 after 1; 5 is independent (it needs only the format of 1); 6 last.

1. **Format, builder and checks.** The `[[field_set]]`, stamps, the tile closure and renumbering, the tables, block
   definitions in chunks, the refusals, the new directory families. Files: `crates/ssd-mod/src/field_set.rs` (new),
   `map.rs`, `tiled.rs`, `family.rs`, `image.rs`, `check.rs`, `lib.rs`, `xtask/src/mod_tileset.rs`,
   `docs/mods/maps.md`.
2. **Runtime (done).** The hooks of the table above, the palette and the cycle colours (locate the cycle first), a real-ROM
   test with collision, ground and a battle's return. Files: `crates/ssd-game/src/mods/field_set.rs` (new), `maps.rs`,
   `mods.rs`, `crates/ssd-game/tests/field_set_real_rom.rs` (new). Gates: the quick replays and `standalone-diff`.
3. **HD.** The two fixes (the first can ship on its own now), composing map art from stamps. Files:
   `crates/ssd-hd/src/world/map.rs`, `crates/ssd-hd/src/pack.rs`, `crates/ssd-mod/src/map.rs` (the shared block
   address), `image.rs` (`MapArt`), `xtask/src/mod_map_art.rs`, `docs/mods/art.md`. Gate: `hd-parity` on `battle` and
   `wander`.
4. **Doors and interiors (E2).** Interiors are ordinary pack maps with an indoor set, not the game's town screens.
   Files: `crates/ssd-mod/src/map.rs`, `trigger.rs`, `crates/ssd-game/src/mods/triggers.rs`, `docs/mods/maps.md`,
   `triggers.md`.
5. **Tile art pipeline** and the island city's first stamps: source art at 4x to a quantised 1x picture per row, a
   walk mask, a tile count report. First, one test sheet that proves a street and a house fit the budget. Files:
   `tools/mods/field-stamps.py` (new), the story pack's `tiles/` (its art stays untracked, as the other chapter art),
   `docs/mods/art.md`.
6. **Rebuild M1's maps** on the new tiles, with house interiors; try priority tiles for roofs; phone test. Files:
   `examples/story-trunks/maps/`, `tiles/`, `pack.toml`, `triggers.toml`.
