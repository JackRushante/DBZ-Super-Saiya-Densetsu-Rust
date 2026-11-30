# HD art in data packs

A data pack can give its own pictures in three places: the HD art of a pack map (what the Enhanced picture draws over
the map), the picture of a face (the portrait the game shows for a face index, which the game draws in its own
small size), and the picture of a battle pose, in every frame or while a condition holds (a pose variant). All are
optional. Without them a pack draws the game's own art.

Packs are data: nothing here is code. The Enhanced picture reads the HD files at 4x the game's size. The game itself
reads only the SNES art, which is derived from the HD picture of a face when the pack is built.

## Pack map art: `[[map_art]]`

```toml
[[map_art]]
map = 64
tiles = "art/hd/maps/64/t{x}_{y}.webp"
```

The map is the pack map `map` (its `[[map]]` entry). The HD picture of the map is cut into tiles, one tile per block
of 256 x 256 game pixels: `{x}` is the tile's column, `{y}` its row. A tile is a WebP or a PNG of 1024 x 1024 pixels
(4x). A lossy WebP is the one for a large map: the 576 tiles of a map of 24 x 24 blocks are about 90 MB, against 780 MB
as PNG. A map of 8 x 6 blocks needs 48 files, `t0_0.webp` to `t7_5.webp`. Each file must exist and be that size; a map art entry
whose map is not in the pack is refused.

The art is found by the map's layout (its size, its grid and the tile set), so a tile is drawn where the game draws
the map. The Enhanced picture reads the original blocks only: while the camera shows a pack block definition (a block
id from `$78`), that frame is drawn without the map art. Keep such blocks outside the camera's view until the picture
reads them.

### A map's art from the original blocks: `xtask mod-map-art`

A pack map painted with the original blocks can take its HD art from original maps that have the same blocks:

```
cargo run --release -p xtask -- mod-map-art <pack> --map <id> --from-map <n>... --store <art store>
    [--feather <px>] [--ground <RRGGBB>] [--variety] [--allow-cuts]
```

The command writes the tiles of the pack's `[[map_art]]` entry of map `<id>`. For each cell it takes the tile of the art
store (`maps/index.json`) from a place where an original map named by `--from-map` has the same block. `--from-map` may
be given more than once, for a map that mixes the blocks of several. Where there are several places, it takes the one
whose neighbours are most like the cell's, because a cliff or a coast reaches over the edge of its block (a tie takes
the map named first, then the first place in row order). A map with a block that none of the named maps has is refused,
with the blocks named; so is a new block (`$78` and up).

The layout is checked first, because no blend can hide a cut rock: some blocks hold only a part of a larger formation,
and beside a block that does not hold the rest it ends in a straight line, in the HD art and in the console's picture
alike. A rock of a block goes past one of its sides where, at every place of the block on the maps named, the field's
collision is solid on both sides of that edge; a map whose cell across the edge is not solid there (within 16 pixels of
the 256) cuts it. The command refuses such a map and names every cell, side and pair of blocks; the way out is to place
the blocks as they stand together on the original maps, or to use blocks that are whole by themselves. The map's own
outer edge cuts nothing. `--allow-cuts` draws the map all the same.

- `--feather <px>` (48 by default, 0 to 512, in pixels of the 4x art) blends the seams between tiles that were not
  neighbours where they come from. In a band of that width on each side of an edge, a tile is mixed with what the other
  tile's map has next to it there (past that map's end, the other tile mirrored), half and half at the edge and not at
  all at the band's inner end. Only pixels of a like colour are mixed: two textures of the ground fade into each other,
  and a rock never shows through the ground (a rock cut at the edge of its block stays cut). Tiles that were neighbours
  are left as they are.
- `--ground <RRGGBB>` repaints the green of the grass in that colour, keeping its light and dark: grass, tufts and low
  hills become bare ground, while rock, sand and water stay. The field has no outdoor rocky ground of its own, so
  `examples/story-trunks` makes its wasteland this way (`--from-map 5 --from-map 0 --ground B08260`). It changes the HD
  art only; the SNES picture keeps the colours of the map's `palette_like`.

- `--variety` keeps a large open ground from looking tiled, where many cells have the same block. It works on the cells
  of open ground, which it knows by their picture: nearly all of the tile, and nearly all along its edges, has one
  colour, so no cliff, coast or rock reaches into it. Such a cell takes the tile of any place of its block with open
  ground of that colour, mirrored left to right, top to bottom, both or neither (never the mirror image of the cell
  west or north of it; never rotated, since the ground is seen at a slant). A few small things of the source maps' ground (rocks, pebbles,
  tufts, patches of sand), cut out with a soft edge, are laid on it: only where all they cover is ground, and never
  across the tile's edge. Cliffs and formations stay as they are. Over the whole map, the light and the warmth vary a
  little, in one smooth field with no step at a seam. The outermost pixels of an open tile are redrawn from those inside,
  because a source tile can end in a sliver of the block that was next to it. Every choice follows from the cell's
  position. The SNES picture is not changed: where the HD tile is mirrored, its patches are not where the SNES picture
  has them, which matters only to what the eye sees on open ground.

A tile whose name ends in `.webp` is written as a lossy WebP (quality 85, sharp colour edges), any other as a PNG. With
`--feather 0`, no `--ground` and no `--variety` a PNG tile is a plain copy of the store's file. The same input gives the
same files.

The tiles are derived from the game's art and are never tracked: the command writes inside a repository only where git
ignores the files (the pack's own `.gitignore`, as in `examples/story-trunks`). The pack is refused until they are made.

## Faces: `[[face]]`

```toml
[[face]]
id = 0
hd = "art/hd/faces/goku.png"
```

The face `id` (0 to 255) is the index the party record and the corner portraits use, and the one a message's
`{portrait N}` names. The HD picture is a PNG of 128 x 128 pixels (a face is 32 x 32 game pixels at 4x). The game's own
faces are 0 to 104; the indexes 105 to 255 are free for new faces. In a chapter with a cast (`chapters.md`, "The cast"),
the index of a cast unit is drawn with the face its slot names, except in a battle's portraits and the dialogue (below).
The HD menus draw a pack's face in place of the ROM's.

**A fighter's portrait in a battle.** The battle asks for the portrait of the unit a fighter is drawn as, which for a new
unit is its `sprite_like`. A new unit (105 and up) whose own id has a `[[face]]` in the set is portrayed by that face
instead, on either side, while it is drawn as its `sprite_like` (a unit turned into another form shows that form's). So a
pack gives a fighter his own portrait with a face at the unit's id, and a unit without one keeps the borrowed portrait.
For a unit of a cast, that face is shown in the battle and by a message's `{portrait N}`, and the menus show the slot's
face.

The game's portrait is 16 tiles of 4 bits, in a 4 x 4 grid, shown in a 32 x 32 box. The image derives those 16 tiles
from the HD picture, in the palette row the game draws the face in (the colour row 6 of the field menu, which is the
palette of object 28). A face request that loads a palette of its own (a message's portrait, a battle's command
screen) is given that row for a pack's face: the game's table of face palettes ends at face 104. The derived tiles are
written into the face's record in both of the record's two pictures, so the picture the game shows is the face. The
record is an LZ stream of 32 tiles, the same stream format as the game's
own portraits (`docs/re/data/menus.md`, "Corner faces").

Two cells of the picture that derive the same 8 x 8 tile show the HD art of the first of them: the art is found by the
tile, not by the cell. Paint such cells alike.

## Pose variants: `[[pose_variant]]`

```toml
[[pose_variant]]
art = "battle-goku-ssj-000"
when = "kaioken"
file = "art/hd/variants/battle-goku-ssj-000.png"
margin = 24
```

A variant replaces the picture of one battle pose, in every frame or while a condition holds. `art` is the name of the object's
picture in the HD art (its file's stem). `when` is a condition, by name:

- `always`: every frame. The variant is drawn whenever the renderer draws the object, so a pack can give any battle pose bigger
  art (for Super Saiyan Goku, hair that stands up past the box of the original sprite).
- `kaioken`: the Kaioken of Super Saiyan Goku, on when `$0C36` bit 7 is set and a party record has unit `$3B`
  (`docs/re/data/kaioken-bp.md`, section 4).
- `unit N` (`unit 107`; `N` from 0 to 254, written without a sign or leading zeros): only for the fighter that is unit
  `N`. It gives a unit that borrows another's battle picture its own art, so that both can be in one battle, each drawn
  with its own (the rule is below).

`file` is a PNG: the object's own picture, grown by `margin` pixels on each side. The pixels are four to a game pixel, so
`margin` is a multiple of 4 (a whole game pixel), up to 96.

- While the condition holds, the variant is drawn over the box of the object's picture grown by the margin: the margin shows
  past the sprites it grows from. Its colours are its own (the palette of the pose does not recolour it); the screen's fade
  still dims it. A pixel that another object shows is not drawn over. These rules are the same for every condition.
- An object has at most one variant for each condition: one `always`, one `kaioken` and one for each unit of the same art
  are allowed. A specific condition (`kaioken`, `unit N`) wins over `always`: the `kaioken` variant is drawn while the
  Kaioken is on, the `always` variant in every other frame, and the order of the entries does not change this. Between two
  specific conditions that both hold (`kaioken` and the unit of Super Saiyan Goku), the earlier entry is drawn.
- `unit N` is decided pose by pose, by the OBJ palette of the pose's sprites and the work RAM from before the frame ran
  (`docs/re/data/battle.md`, "Which fighter a palette shows"). In the formation view (the opening and the command screen
  of a round) the palettes 1 to 3 are the enemies of the first three slots that are in the battle. In an action, palette 1
  is the party fighter whose turn it is and palette 2 the enemy. In every other case no unit is named and the variant
  does not hold: another state of the game, another palette, a fighter drawn as BG tiles (the fourth and fifth enemy
  slots), an effect, a field figure, and the party side's frames of Vegeta's "I don't want to!". The variant `art` is the
  object of the borrowed picture (the name the renderer draws those pixels from).
- The variant is drawn only where the renderer draws the object it names. When several units have the same pixels, the
  renderer draws the pose from one unit's art, and only that unit's variants apply: for Goku, the rule below; for the others
  (the three Saibamen), the unit with the most poses in the index, recoloured to the pose's palette.
- Goku: Super Saiyan Goku's poses `battle-goku-ssj-000` to `007` have the same pixels as the normal Goku's `battle-goku-000`
  to `007`. While a party record has unit `$3B` (Super Saiyan Goku), those pixels are drawn from `battle-goku-ssj-NNN`, so
  its variants (an `always` one included) are drawn, margin included. Without that unit in the party (the normal Goku,
  before the transformation), they are drawn from `battle-goku-NNN`, whatever the number of poses of each set, and no
  variant of `battle-goku-ssj-NNN` is drawn; a variant of `battle-goku-NNN` is drawn then, and not for Super Saiyan Goku.
- A file that is missing, or whose size is not the object's picture plus the margin, is not drawn (the log says why): the object
  is drawn as it is. The pack loads without its pictures.
- A pack is refused at load when a variant names no condition the game has, a margin that is not a whole game pixel or is
  over 96, or a second variant of one object for one condition.
- An object's variant for one condition is a slot, as a data entry is: two packs that give one object a variant for the same
  condition are refused together, and the set names both packs. A variant for `always` in one pack and one for `kaioken`
  of the same object in another are two slots: both are drawn, with the precedence above.
- The HD pack itself can carry variants: the shared `hd-pack.zip` has a `variants/` folder (`variants/index.json` and a picture for
  each), which the install puts in `art/variants` of the installed pack (`ssd_hd::pack::Pack::pose_art`). They are the same
  thing as a data pack's: the same margin, drawing and rules, the Goku rule included (the pack gives the 27 poses of
  Super Saiyan Goku, `battle-goku-ssj-000` to `026`, an `always` variant with the hair standing up, margin 76). The precedence
  is a data pack's before the HD pack's own: while a variant of a data pack holds for an object (`always` or `kaioken`), it is
  drawn and the HD pack's own is not; the HD pack's own is drawn in every other frame (so `ssj-kaioken` shows its Kaioken poses
  while the Kaioken is on, and the pack's hair otherwise), and when the data pack's picture cannot be drawn. An old
  `hd-pack.zip` has no variants: its poses are drawn in their box, as before. The `ssj-goku-hd` mod is redundant with the pack.
- Only the Enhanced picture draws variants; the Classic game is not changed. A `.ssdpack` zip's variants are drawn from its
  files unpacked into the cache (see "Limits").

The example pack `examples/ssj-kaioken` gives the 27 poses of the Super Saiyan Goku, `battle-goku-ssj-000` to `026`. Their
pictures are the poses redrawn with the Kaioken's aura (since 1.1.0 on the art of `examples/ssj-goku-hd`, with a
margin of 96 to hold the hair and the aura), made locally from the installed HD art: `xtask kaioken-art
examples/ssj-kaioken` copies them from `.work/m10/kk-art/variants/`. They are derived from the game, so the pack's `art/`
folder is not tracked. The variants of ids 000 to 007 are drawn, while their condition holds, for the poses that have the same
pixels as `battle-goku-000` to `007`: the Super Saiyan art draws those poses while Super Saiyan Goku is in the party. The
variants of the other ids apply where the battle draws them under their own names: `battle-goku-ssj-020` is drawn so in the
`secret-ssj-frieza` replay (frame 8375, the power-up). That replay never turns the Kaioken on: to see a Kaioken variant there,
set it with `--wram` (`$0C36` bit 7, and unit `$3B` in a party record where the frame has none).

The example pack `examples/ssj-goku-hd` gives the same 27 poses an `always` variant: the Super Saiyan Goku redrawn with golden hair
standing up in tall spikes, which rise past the box of the original sprite (`margin = 76`, the hair of the tallest pose rises 75
art pixels). Its pictures are made locally from the installed HD art, one picture per pose, each the pose's own picture grown by the
margin with the body where the installed art draws it, so the pose does not move; the pack's `art/` folder is not tracked.

### Cut poses: `xtask mod-pose-cuts`

The game draws a fighter who crosses the edge of the screen with the pieces that are on it, and the HD art has those cut
poses as poses of their own: a dash, a flight to the enemy or a fall shows many of them. A set of variants made for the
whole poses misses them, and the fighter is then drawn with the art of the unit it borrows its picture from for those
frames.

```
cargo run --release -p xtask -- mod-pose-cuts <art folder> --pack <installed HD pack> [--likes <file>]
```

A cut pose needs no art of its own. Where the console's silhouette of a pose is exactly a window of a covered pose's, and
all that is outside the window lies past one straight edge of it, the command crops the same window from the covered
pose's variant. It works on the art folder `tools/mods/story-art.py` reads (below), which it adds to; the variants it
made before are replaced. A set takes the poses of a family (`battle-vegeta`, `gallery-party-vegeta` whatever the unit
it was captured on) that it covers more of than any other set with its condition, and a set for one unit also takes the
pieces of no unit (`noartfix-`, `gapfill-fighter-`). A pose that is no cut of a covered one stays without art.

Some poses are no exact cut and still need no art of their own: the capture left another sprite's pieces on them, or they
are a covered pose a few pixels away. The `--likes` file names them, one `[[like]]` each (the chapter of
`examples/story-trunks` keeps its own in `pose-likes.toml`):

```toml
[[like]]
pose = "gallery-enemy-vegeta-u15-099"   # the pose without art
of = "gallery-enemy-vegeta-u15-070"     # the covered pose it is drawn as
when = "unit 106"                       # the condition of that variant
at = [0, 0]                             # the pose's top left corner in `of`'s box, in game pixels; may be negative
```

The variant is that window of `of`'s variant, transparent past its edge. A pose that has a variant already, or an `of`
without one under that condition, is refused. Look at each result: nothing checks that the two poses look alike.

### Close-ups: a pose variant of `closeup`

A special attack is shown as a close-up: the Mode 7 plane holds one picture of the attacker flying at the other side, and
the picture is that of the unit it borrows from. A unit of a pack gives its own with a pose variant whose `art` is
`closeup`:

```toml
[[pose_variant]]
art = "closeup"
when = "unit 105"
file = "art/hd/variants/closeup-u105.png"
margin = 0
chapters = ["trunks"]
```

- It is drawn while a battle shows its Mode 7 plane and the attacking side's unit is that one (`$14C2` bit 0 says the
  side, `$1401` and `$1441` the units; the main loop's states 4 and `$0C`). `when` is a `unit N`.
- The picture is any PNG with a transparent background, one figure facing the viewer. It takes the place of the plane's
  figure: it is scaled to fit the box of the figure's pixels, centred, and follows the plane's matrix, so it grows and
  flies as the original's does. The rest of the plane is painted in the backdrop's colour: nothing of the borrowed figure
  shows. The screen's fades and flashes of the colour math act on it; a change of the plane's palette alone does not.

### A fighter cut by the side of the screen

A fighter who flies in or out shows only the part that is on the screen, and the HD art has no pose for every such part.
For a fighter whose unit has variants, a part that touches a side of the screen and has no art is drawn from the pose it
is cut from, among the poses that have a variant of that unit: the smallest one of its colours that holds it with every
pixel it lacks past that side. It shows at least 30 % of that pose.

### Every pose has its art: `xtask mod-art-audit`

```
cargo run --release -p xtask -- mod-art-audit <pack folder> --pack <installed HD pack> [--planes <dir>]
```

For every unit that the pack's variants give art, the command lists the poses it would be drawn in the borrowed
picture's art, and a missing close-up, and fails when there is one. The poses it asks for are those of every group of
battle and gallery poses (a name without its number, such as `gallery-enemy-vegeta-u15`) that the unit has a variant for
at least half of; a variant that always holds covers a pose too, and a variant whose picture is missing does not count.
Run it after `mod-pose-cuts`. A pose the HD art does not have at all is drawn as the game draws it, and is not seen by
the command.

It also fails on a variant that is drawn in **another pose** than the one it replaces. It compares the silhouettes at
the game's pixels: what the two share over what either covers. A variant of a pose of the HD pack shares at least half
with that pose's own silhouette; a redrawn costume or hair stays well above that. A close-up is compared, placed as the
game places it, with the figure of the original's plane, and shares at least 0.70 of it (a figure curled on its side
shares about 0.6 of a fighter flying head first at the viewer). The planes come from the ROM: `--planes <dir>` names a
folder with `u<unit>.png` for each unit that has a close-up, each the `plane-idx.png` of the plane its attack shows
(`xtask hd-art m7dump`, or `xtask shots --hd-scale 4 --gaps <dir>` on a frame of the close-up, which writes it to
`<dir>/m7-<key>/`). A unit with no picture there fails; without `--planes` the close-ups are not checked, and the
command says so. The planes are derived from the game: keep them out of git. The check is coarse. It cannot tell a back
view from a front view with the same outline, or see that a head is cut off while most of the figure is in place: look
at each new picture.

A close-up's face matters as much as its outline: the last frames of the attack zoom into the middle of the plane's
figure, so a picture's face sits where the original's does.

## Field figures

The figures of the field (the walking figure and the map's objects) are redrawn with the same `[[pose_variant]]`: `art` is
a field object of the HD pack, whose name starts with `field-`, and `when` is `always` (no other condition names a field
figure: `kaioken` is not tied to one, and `unit N` never holds for one). With `chapters` the figure is redrawn in those
chapters alone (`README.md`, "Chapter scope"). A data pack cannot add a field object: a new character takes the picture of a
figure of the original and redraws it.

```toml
[[pose_variant]]
art = "field-frieza-force-018"   # one frame of the figure
when = "always"
file = "art/variants/field-frieza-force-018.png"
margin = 16
chapters = ["trunks"]
```

- The renderer finds a figure by its pixels, not by the object or the character that shows it. A variant therefore redraws
  every figure on screen that has those pixels while it applies: give each new character a picture that no other figure of
  the chapter has, the walking figure included.
- A figure has a picture per frame (a standing or walking object usually two, one that does not move one): give each its
  variant. A walking frame that the game draws flipped is the same object, and its variant is flipped with it.
- A frame the HD pack has no art for cannot be redrawn.
- `xtask shots ... --hd-scale 4 --gaps <dir>` prints the art name of every figure of a frame (README, "Headless
  reverse-engineering tools").

**The walking figure.** The game has three: Goku, Gohan and Piccolo. The leader does not choose it, and neither does the
order of the party (the Order screen): the map does, and some scenes of the original change it by who is in the party. A
character without one of the three, a cast slot included, therefore needs no walking figure: whoever leads, the game
draws one of the three. A pack map has the walking figure of its `sprites_like` map: Goku with `0`, Piccolo with `5`,
Gohan with `9` or `16`; a scene can name another one (`triggers.md`, "The walking figure"). A variant of a
`field-goku-*`, `field-gohan-*` or `field-piccolo-*` walking frame redraws the walking figure.

**Figures to borrow.** The pictures an object of a pack map can show are also those of its `sprites_like` map
(`maps.md`, "Objects"): with another map's, a record is drawn from the wrong tiles. The records below were drawn on a pack
map; the HD names are those of the shared HD pack.

| `sprites_like` | Records: figure (HD art) |
|---|---|
| `5` | 2, 56: Krillin (`field-krillin-000`, `001`); 3, 10, 57: Yamcha (`field-goku-012`, `013`); 4, 58: Tien (no HD art); 5, 59: Chiaotzu (no HD art); 6: Nappa (`field-frieza-force-022`, `023`); 7, 9: Vegeta (`field-vegeta-000`, `001`) |
| `9` | 11: Bulma (`field-bulma-000`, `001`); 12, 13: a Namekian (`field-namekians-003`, `004`); 16: Zarbon (`field-frieza-force-001`, `002`); 17: Dodoria (`field-frieza-force-010`, `011`); 18: Frieza in his hover chair (`field-frieza-force-003`, one frame); 19: a soldier (no HD art) |
| `16` | 31, 34, 68: Jeice (`field-frieza-force-018`, `019`); 32, 35, 69: Burter (`field-frieza-force-012`, `013`); 33, 65: Ginyu (`field-frieza-force-020`, `021`); 66: Recoome (HD art for one of two frames); 67: Guldo (no HD art) |
| `17` | 36: Frieza standing (`field-frieza-force-004`, `005`) |

## A chapter's own art: `examples/story-trunks`

The pack's faces, object pictures and pose variants are derived from the game's art, so git ignores them (the pack's
`.gitignore`). `python tools/mods/story-art.py <art folder>` copies them into the pack: `variants/` with
`variants/index.json` (a list of `{art, file, set, when}`), `faces/150.png` to `155.png` and `159.png`, and
`objects/40.png` to `42.png`, all 128 x 128 pictures with the black frame. It also writes the `[[pose_variant]]` entries at the end of
`pack.toml` again from the index (every one with `margin = 0`, limited to the chapter). The map's tiles are made apart
(`xtask mod-map-art`, above); the script copies those the art folder keeps (`hd/maps/64/*.webp`). The pack is refused until the faces, the object pictures and the tiles are there; a pose
variant whose picture is missing is not drawn.

The chapter's `[[face]]` entries give some of the pictures to more than one id (`pack.toml`): the units' ids, for their
portraits in battle, and faces 0 and 59, so that Goku has his Yardrat clothes in the chapter.

## Limits

- The HD art of a pack given as a `.ssdpack` zip (map tiles, face pictures, pose variants) is unpacked once into
  `cache\mods\` of the data folder, one folder per pack id, version and zip size, and the Enhanced picture reads it from
  there. The SNES art (faces and everything else) is read from the zip.
- A face is derived when the image is built. A picture that is not a PNG, or not 128 x 128 pixels, is refused with the
  pack and file named.
- Two packs cannot give the same face index (the same rule as every other slot).

## Making the tiles: `xtask art-derive`

```
cargo run --release -p xtask -- art-derive <hd.png> <face|tiles> <out dir> [--palette <file>]
```

The command derives the SNES art of one HD picture and writes four files into `<out dir>`:

| File | Contents |
|---|---|
| `palette.toml` | the 16 SNES colours (`words`, 15-bit `0BBBBBGGGGGRRRRR`); word 0 is transparent |
| `tiles.bin` | the 4-bit tiles, 32 bytes each, in the layout the game holds in video memory |
| `tiles.lz` | the stream the game decodes: the tiles of a sheet, or a face's record (32 tiles) |
| `map.toml` | the cells row by row as `[tile, h flip, v flip]`, with `columns` and `rows` |

- `face` takes a 128 x 128 picture and derives its 16 tiles. Without `--palette` the palette is chosen from the
  picture; a pack uses the game's row (see above), so `--palette` takes a palette file of the same form as
  `palette.toml`.
- `tiles` takes a map sheet: a multiple of 32 pixels each way (8 game pixels at 4x). Each distinct tile is kept once,
  and a cell that is another tile flipped shows it with the flip.

The derivation: a game pixel is the alpha-weighted average of its 4 x 4 block; a block whose alpha averages under 50 %
is transparent. The colours are reduced to the 15-bit SNES colours, and each pixel takes the nearest colour of the
palette. A palette without `--palette` is chosen by median cut on the picture's colours (at most 15, deterministic).

Budgets: a face is exactly 16 tiles. A sheet may hold at most 432 distinct tiles, the field's tile set; a picture that
needs more is refused with the number to merge.

## Where the files go

The folder `<out dir>` must not be inside the repository unless it is under `.work/`: the command refuses it.
