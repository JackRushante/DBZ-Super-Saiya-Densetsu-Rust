# Maps in data packs

A data pack adds a field map: a room, a town of its own, a cave, with its own size, its own block grid, its own
objects, encounter zones, music and palette. A pack map takes an id from 64 to 127. Its art is the game's own field
art: unless the map names a field set (below), the tile set, the metatile table and the walk attributes of the field stay
as they are, so a pack map is built from the blocks the game already has, plus new block definitions made of the game's
existing metatiles. With a field set the map has tiles, colours and collision of its own.

## The manifest

```toml
[[map]]
id = 64
file = "maps/room.tmj"
```

The file is a Tiled map in JSON (`.tmj`). Tiled's XML format is not read. A pack may name several maps, one id
each; two maps of one id, of one pack or of two, are refused when a session takes both. A `[[map]]` may be limited to
chapters with `chapters` (`README.md`, "Chapter scope"): it is then in their sessions only, so two chapters may each have a
map of one id, and a map that two chapters cross is one entry that lists both. Whatever names a map by id (a trigger, a door,
a shop, a chapter's `map`, `[[map_art]]`, `[[map_prop]]`, `[[battle_background]]`) means the map of that id in the session;
an entry that two maps of its sessions would fit is refused until its `chapters` say which.

```toml
[[map]]
id = 67
file = "maps/mountains.tmj"
chapters = ["androids", "cell"]
```

## The Tiled map

The map is orthogonal, with 256 x 256 pixel tiles: one tile is one block. `width` and `height` are the size of the
map in blocks. The tilesets are embedded in the map file (Tiled: *Embed Tilesets*); a tileset named by `source` is
refused.

Map properties (integers, the original maps `0` to `47`):

| Property | Meaning |
|---|---|
| `music_like` | the original map whose music the pack map plays |
| `palette_like` | the original map whose background palette (and face palette) the pack map uses |
| `sprites_like` | optional: the original map whose sprites the pack map loads, which are the walking figure and the tiles and palettes of the objects' pictures. Without it, `palette_like` |
| `field_set` | optional, a string: the `id` of a `[[field_set]]` of the same pack, whose stamps the block definitions may name (see "Field sets") |

Layers, by name:

| Layer | Type | Content |
|---|---|---|
| `blocks` | tile layer, the size of the map | the block of each cell |
| `objects` | object layer | one point per object (an NPC) |
| `zones` | object layer | one rectangle per encounter zone |
| `start` | object layer | exactly one point: the start, in pixels |

Positions of objects and of the start are whole numbers of pixels, inside the map. The map is at most `128 x 128`
blocks.

### Blocks

The blocks of the original are a tileset of 120 tiles (`$00` to `$77`): tile `t` is block `t`. The tool
`counter` is a wall the party can talk across: the quarters of a shop's counter. It is the original's value `44`; on a pack
map the talk reaches 32 pixels past the usual spot (the original: 16), so that a shopkeeper can stand behind a deep counter.

`cargo run --release -p xtask -- mod-tileset <folder>` writes one, `blocks.tsj` with `blocks.png`, rendered from the
game's own art, so that an author can paint with the blocks. The folder must be under the repository's `.work/`
directory or outside the repository; the tool refuses any other place. The picture is only an aid to painting:
its colours follow the background palette of map 0, and the palettes the tiles name other than 2 to 5 are an
approximation of the game's.

A new block is a tile of a second tileset, one that holds the new blocks only, whose tiles each carry a property
`metatiles`: a string of 256 numbers, the metatiles of the block row by row (16 numbers a row). A metatile number
`n` is the metatile in row `n / 16` and column `n % 16` of the game's metatile table, so `0` to `4095` are
addressable and the game's own metatiles are the ones that exist. The tiles of that tileset are numbered `0, 1, 2`
in order; tile `t` is block `$78 + t`. A map has at most one such tileset and at most 136 new blocks (the block ids
`$78` to `$FF`). The definitions are stored in files of at most 63 blocks (512 bytes each, one file in one 32 768-byte
bank): the first holds the grid, padded to 256 bytes, and up to 63 definitions (one fewer for each further 256 blocks of
grid past 257), and each further file holds up to 63 more, so a map may have 120 new blocks. A map of 63 or fewer new
blocks is stored as before. `mod-check` refuses a map with more than 136, naming the limit.

A block is not a picture: the walls and the floor of a pack map come from the metatiles the block uses, as they
do in the game's own blocks. A metatile that is a wall in the game is a wall in a pack map.

### Objects

Each point of `objects` has two integer properties, and may have the two of "Objects shown by a flag" below:

| Property | Meaning |
|---|---|
| `object` | the original's object record, `0` to `71`; the record gives the object's sprite and its kind |
| `message` | the message id of the original (`0` to `65535`), recorded in the pack (see below) |

The tiles and palettes of the objects' pictures are those the `sprites_like` map loads, as is the party's walking
figure: a record of another set of maps is drawn from the wrong tiles. `art.md`, "Field figures", lists which records
are drawn well with which `sprites_like`, and how a pack redraws one in the Enhanced picture. A pack map loads its own
sprites on every load, one a scene's `gomap` asks for included (on an original map, a load while a scene runs keeps the
sprites of the map before). A scene can name another walking figure (`triggers.md`, "The walking figure").

Some records of the original start a scene of its story when the party walks into them. On a pack map records `16`, `17`
and `18` start nothing: they block the way and speak their message, like any person. The other records keep the
original's scene (record `19` starts one that ends in a battle).

A map has at most 16 objects. The hide flags of the original are not read: an object is always shown, unless it
names a flag of its own.

#### Objects shown by a flag

A figure that appears or leaves during the story names an extended flag (`state.md`), with an integer property:

| Property | Meaning |
|---|---|
| `shown_if` | optional: an extended flag, `0` to `2047`; the object is shown only while it is set |
| `hidden_if` | optional: an extended flag, `0` to `2047`; the object is not shown while it is set |

An object with both is shown while the first flag is set and the second is clear. An object with neither is always
shown. A hidden object is not on the map at all: it is not drawn and cannot be talked to. It still counts among the
16.

The flags are read when the game loads the map's objects. A scene that changes a flag with `flagx.set` or
`flagx.clear` (`scenes.md`) shows the change at the next load of the map: a scene that must show it at once goes on
with a `gomap` to the place the party is at. A saved game keeps the flags, and a Continue shows the map by them.

A figure that moves is two objects, one at each place, with `hidden_if` on the old one and `shown_if` on the new one,
naming the same flag. A scene command that names a map object by its slot (the order of the points of `objects`, from
0) finds each object in its own slot whichever ones are hidden.

### Zones

Each rectangle of `zones` gives the blocks it covers, from its pixels: the zone is the blocks whose pixels the
rectangle touches. It has the integer property `level`, and `group` or `groups`:

| Property | Meaning |
|---|---|
| `level` | the encounter level, `0` to `255`; `0` gives no battles in the zone |
| `group` | an integer: the encounter group every battle of the zone is: an original one (`0` to `111`), or a new one (`112` to `254`) that a `[[group]]` of a pack of the set gives (`tables.md`) |
| `groups` | a string, in place of `group`: one to eight group ids separated by commas (`"112,113,113"`). As in the original, whose zones list eight groups each, a battle takes one of eight picks at random; the list fills them in order, again from its start until all eight are full |

A map has at most 255 zones. The zones are tested in the order the layer gives them, and the first rectangle that
holds the camera's block decides. A map with no zone has no random battles. A zone whose level is `0` gives no
battles. While the party flies the level is one more, and one more again when the game's bit 6 of the same flags is
set, as in the original.

While the party walks, a pack map's level is taken when the map loads. A block outside every zone clears it, and walking
back into a zone does not give it back before the next load (a door, the end of a battle, a loaded game). So the zones
must cover the places the party arrives at and the ways between them: one zone over the whole map is the simplest.

## Field sets

A field set gives a map new field tiles, its own colours and its own collision. The author draws **stamps**: rectangles
of 16 x 16 pixel cells (a pavement, a wall, a house front). The image builder deals with tiles, numbers and tables.

```toml
# pack.toml
[[field_set]]
id = "city"
file = "tiles/city.toml"
```

```toml
# tiles/city.toml
palette = "city.pal.toml"          # rows 2 to 5, 16 BGR15 colours each (or keep_original_rows = true)

[[stamp]]
name = "wall"
picture = "wall.png"               # our own art at 1x, 16 pixels a cell, in the colours of the quarters' palette rows
hd = "wall@4x.png"                 # optional: 64 pixels a cell, for the composed HD art of the map (mod-map-art)
row = 2                            # the palette row: one number, or one for each 8 x 8 quarter (row by row)
walk = ["wall wall", "free free"]  # one string for each row of quarters: free, wall, high_wall, counter, shape0 to shape5
ground = "plain"                   # plain, raised or water: one value, or one for each cell (row by row)
```

The palette file is TOML with `rows = [[...16 numbers...], ...]`, four rows (palette rows 2 to 5); the first colour of a
row is the transparent one. A map names its set with the map property `field_set = "city"`, a set of its own pack. In the
second tileset's `metatiles` strings an entry is an original metatile number (`0` to `335`) or `stamp:cell`, the cell
of a stamp counted row by row (`wall:0`). The cells of the stamps are the new metatiles, numbered from 336 in the order
the stamps and their cells are written in the set file (a set holds at most 4096 numbers).

`cargo run --release -p xtask -- mod-tileset <folder> --pack <pack> --set <id>` writes a Tiled tileset of the cells
(`<id>.tsj` with `<id>.png`; the tile property `metatile` is the number to write), so that blocks can be painted.

The picture's colours are matched to colours 1 to 15 of the palette row of their quarter, so a picture drawn with
other colours is refused. A pixel is never transparent (the picture is the bottom of the field), and a side is a
multiple of 16.

At load, for each set that a map names, the image builder:

1. takes the metatiles the blocks of every map of the set use (the new blocks, and the original blocks the grid places);
2. gathers their tiles: the originals' from the player's ROM (a pack holds nothing of the game), the new ones cut from the
   stamps; equal tiles, and tiles that are mirrors of each other, are stored once;
3. renumbers them into at most **512 tiles** (the game's VRAM from `$3000`) and writes the set raw (up to 16 KiB);
4. writes the metatile table (the originals keep their numbers, with their tile numbers rewritten; the new ones follow
   from 336), the walk table (the game's layout: one attribute byte for each quarter of a metatile) and the ground table
   (one byte a number), and the 128 bytes of the palette.

These are the families `field_set_tiles` (a 16-bit count of tiles, low byte first, then the tiles), `field_set_metatiles`, `field_set_walk`, `field_set_ground` and
`field_set_palette` of the image (slot: the set's number, from 1 in the order of the packs), and `map_field_set` (slot: the
map's id; one byte: the set's number). A set no map names is read and checked, and not built.

So the budget counts only what a set's maps use, not a fixed number of tiles beside the game's 432. A set whose maps use
many original blocks fills up fast: one large original map alone takes up to 339 tiles.

### Original metatiles and the set's colours

A set's palette replaces the map's background palette. Original metatiles keep their art only if the colours they use
are the ones their palette rows have in the set, so a map that uses original blocks with a set whose rows differ is
refused, with the number of metatiles for each map. `keep_original_rows = true` takes the four rows from the maps'
`palette_like` instead (the set file then has no `palette`, and the maps of the set share one `palette_like`): the stamps
are drawn with the colours of those rows, and original metatiles look as they do in the game. An original metatile that
draws with a row other than 2 to 5 is refused.

### The game's row 4 animation

On its outdoor maps the game animates the background palette's row 4: every 8th frame it copies one of four frames of the
whole row over the shadow of the palette. That would overwrite a set's row 4, so **a map with a field set has no such
animation**: the game's routine returns at once for it. All 15 colours of row 4 belong to the set, like the other rows. A
map without a set keeps the animation, as before (a pack map's `music_like` and `palette_like` do not matter for this).
The set's art does not move: water is drawn still.

### What is refused

Each refusal names the set, and the stamp, the map or the cell:

- more than 512 tiles (with the count, and the count of each map alone), more than 4096 metatile numbers, a table past its
  bank;
- an unknown stamp or cell in a metatile entry, a set the pack does not have, `stamp:cell` in a map without `field_set`;
- a picture that is not a multiple of 16 pixels, a transparent pixel, a colour outside the colours of its quarter's row;
- the walk values `exit` (`10`) and `40` to `7F` other than `counter` (they belong to places a pack map does not have), and any name that is not
  in the list above;
- original metatiles whose colours the set changes (see above);
- a stamp without `hd` in a map whose HD art is composed from the stamps (checked by the composing tool).

The set's data is part of the set id.

### At run time

The game loads a field map in one place, and a pack map with a set changes these things there. Each is skipped for a map
without a set, so the original maps run the original's code:

- the pointer to the metatile table (`$0707-$0709`) is the set's table (the next load of an original map writes the
  game's again);
- the set's tiles are written to VRAM from word `$3000`, right after the game's own upload (the screen is blanked), so a
  battle's return, a menu that reloads the map and a `gomap` all restore them;
- the walk attribute of a quarter and the ground byte of a metatile come from the set's tables (the game reads the ground byte only on its flight path);
- the set's four palette rows replace the map's background palette rows 2 to 5, and the row 4 animation is off (above).

The set's tiles take at most the game's 512 tile places (`$3000-$4FFF`); the game's own tiles that the set does not name
are gone from VRAM on that map. A chapter's save is judged against the set's walk table when the host puts a stranded
party back on its start (`home.rs`), as against the game's for any other pack map.

## Limits

| What | Limit |
|---|---|
| id | `64` to `127`, in each session (`README.md`, "Chapter scope") |
| size | `1` to `128` blocks a side; the grid holds width times height block ids |
| original blocks | `$00` to `$77` |
| new blocks | `$78` to `$FF` (136), each 512 bytes, in files of at most 63 (the first with the grid); 63 or fewer are one file |
| metatile numbers | `0` to `4095` |
| objects | at most 16 (the object loader has 16 slots), the hidden ones included |
| shown_if, hidden_if | `0` to `2047` |
| map file | the Tiled `.tmj` is at most 1 MiB (a map of 70 new blocks is about 250 KB); any other data file is at most 32 KiB |
| zones | at most 255 |
| zone groups | 1 to 8 ids, `0` to `254`; from `112` on, a group a pack of the set gives |
| music_like, palette_like, sprites_like | `0` to `47` |

A refused map names its file, the layer, the cell, the object or the value, and the pack is not loaded.

## Interiors

A house, a shop or a training room is a pack map like any other, with its own blocks (an indoor field set, when the pack has one),
no zone and so no random battle, and the music and palette of the original map it names. The outdoor map leads in with a way in
and the interior leads out with a way out, both `[[door]]` tables of a triggers file (`triggers.md`, "Doors"). The way out
brings the party back to the exact place and facing it left from, with the original's fade, and the place is kept in the mod
state, so a save made inside the house loads inside it and the way out still works. The interior's own start (its `start`
object) is for a chapter that starts there. A shop is an object of the map that a `[[shop]]` table makes a shopkeeper
(`shops.md`).

### Arrivals

A door, a `gomap` and a chapter's start give the camera's spot, 128 pixels left of and 120 above the leader. The map load
keeps it inside the map, as the walk does: from `0` to (blocks - 1) x 256 on each axis. A leader nearer to an edge than
half a screen is therefore drawn off the middle, from the first frame.

## What a pack map changes and what it does not

A pack map may change:

- its size, its block grid and its new block definitions;
- its music, its background palette and its sprites: they are those of the original maps it names;
- the background of a battle fought on it (a random battle, a scene's `battle.with`): that of `palette_like`, or of the
  map a `[[battle_background]]` names with `like`; a pack can also draw its own HD pictures for it (`art.md`, "Battle
  backgrounds");
- its start (the position the game's mode 6 init gives it: the position after a story transition; a Continue or a
  `go to map` keeps the position it has);
- pictures drawn on its HD art while a flag holds (`chapters.md`, "Props on the map");
- its objects (where they stand, which original object they are, the message they speak: see `triggers.md`; and the
  flags that show and hide them);
- the scenes a place starts when the party reaches it, and the doors that lead to and from it (see `triggers.md`);
- its encounter zones and their levels and groups.

A pack map does not change, in this version:

- the tile set and the metatile table of the field, unless it names a field set;
- the walk attributes: a wall or a floor is a metatile of the game's, or a stamp's cell of its field set;
- the entrances and the landing spots: a pack map has none; what leads to it is a door or a scene's `gomap`;
- the hide flags of the original's objects: they are not read (a pack object is shown or hidden by `shown_if` and
  `hidden_if`);
- the battle groups: a zone names one, it does not make one (a new group is a `[[group]]` of a tables file, see `tables.md`).

## Checks

`cargo run --release -p xtask -- mod-check <pack>` checks a pack without a game: the map's refusals are reported at
once. The game runs the same checks at load and refuses the pack as a whole.
