# HD art in data packs

A data pack can give its own pictures in four places: the still a scene shows full screen, the HD art of a pack map
(what the Enhanced picture draws over the map), the picture of a face (the portrait the game shows for a face index, which the game draws in its own
small size), and the picture of a battle pose, in every frame or while a condition holds (a pose variant). All are
optional. Without them a pack draws the game's own art.

Packs are data: nothing here is code. The Enhanced picture reads the HD files at 4x the game's size. The game itself
reads only the SNES art, which is derived from the HD picture of a face when the pack is built.

## Scene stills: `[[still]]`

```toml
[[still]]
id = 1
file = "art/hd/stills/city-burns.webp"
```

The picture `file` (a PNG or a WebP) is the still that the scene command `still 1, <pan>` shows full screen
(`scenes.md`, "Scene stills"). `id` is `0` to `255`; an id is given once in a session (two packs, or two entries of one,
that give it for the same session are refused). With `chapters` the entry is limited to those chapters (`README.md`,
"Chapter scope").

- The size is from 1024 x 896 (a screen of 256 x 224 game pixels at 4x) to 4096 x 4096. The Enhanced picture is wider
  than the console's, 372 x 224 game pixels at 16:9: a picture of 1792 x 1024 fills it and leaves room for a pan.
- The picture is scaled until it covers the view, so what does not fit its shape is cut. Along a pan's way it is zoomed
  until the view has at least an eighth of its own size to move (a picture that already has more room is not zoomed, and
  the pan crosses all of it). Across the pan's way the view stays in the middle. A picture of 1024 x 896 shows about two
  thirds of its height at 16:9, and the message window covers the lower two fifths of the screen: the pan `top` keeps a
  face near the picture's top in view.
- The picture is drawn as it is, without transparency, and with no art of the game behind it. The message window
  covers its lower or upper part: keep faces and anything that matters out of those bands.
- It needs the Enhanced picture, not the HD art of the game: a run without an installed HD pack draws it too. With the
  HD art turned off, the screen is black.
- A still is drawn by the pack, like its other art; it is not part of the game's image.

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
the map. The Enhanced picture reads the new blocks of a pack map (ids from `$78`) as the game does, from the definitions
that follow the map's grid, so a map that uses them keeps its map art and its wide picture. The art of a new block is
the tile of the map art at its place. For a map that has a field set, `xtask mod-map-art --composed` makes those
tiles (next section); for a map with new blocks and no field set the author supplies them (the form above refuses a
new block).

A map with a field set has its own metatile table in the image, not the game's `09:EFB0`. The map art carries that
table's address, and the Enhanced picture finds the art by it, so the art of a set's map is drawn where the game draws
the map. A map with a field set and no `[[map_art]]` entry draws no HD art: it falls back to the game's picture, as a
map without an entry does.

### A map's art from the original blocks: `xtask mod-map-art`

A pack map painted with the original blocks can take its HD art from original maps that have the same blocks:

```
cargo run --release -p xtask -- mod-map-art <pack> --map <id> --from-map <n>... --store <art store>
    [--feather <px>] [--ground <RRGGBB>] [--variety] [--allow-cuts] [--chapter <id>]
```

The command writes the tiles of the pack's `[[map_art]]` entry of map `<id>`. Where chapters each have a map of that id
(`README.md`, "Chapter scope"), `--chapter` takes that chapter's map and entry; without it every entry of the id is
written. For each cell it takes the tile of the art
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

### A map's art from a field set: `xtask mod-map-art --composed`

A pack map that names a field set (`maps.md`, "Field sets") gets its whole-map pictures composed from the HD pictures
of the set's stamps:

```
cargo run --release -p xtask -- mod-map-art <pack> --composed --map <id> [--store <art store>] [--quality <1-100>] [--chapter <id>]
```

It writes the tiles of the pack's `[[map_art]]` entry of map `<id>`, one of 1024 x 1024 pixels a block, as the entry's
file name says (a `.webp` name is a lossy WebP, any other a PNG). `--chapter` is as above. Each cell of 16 x 16 game pixels (64 x 64 at 4x) is
drawn by its metatile number:

- **`stamp:cell`** from the stamp's `hd` picture (`<name>@4x.png`, 64 pixels a cell). Every stamp the map uses must
  have one: the command refuses a stamp without `hd`, naming the set, the stamp and the map, before it writes anything.
  A picture whose size is not 64 pixels a cell is refused too.
- **An original metatile** (`0` to `335`) from the art store, if `--store` is given: the picture of the first place on
  an original map (maps in the store's order, blocks row by row, cells row by row) where an original block holds that
  metatile. The art store's picture shows the colours of that map, and a cliff or a coast can reach into the cell, so
  use original metatiles that are plain ground, or give the set `keep_original_rows`.
- **Else** from the game's SNES tiles of the metatile, drawn through the set's palette (the palette of the map's
  `palette_like` with `keep_original_rows`) and scaled 4x. That is not HD art. The command prints a warning with the
  metatile numbers; draw stamps for them if they show.

The command prints the number of tiles and the bytes written. A repeated block is stored again in each place it stands,
so the size follows the map's area, not its variety: a map of 8 x 6 blocks of noisy stamps came to about 5.8 MB as WebP
(a zip of the folder is the same size, WebP does not compress further), about 120 KB a block; plain art is much smaller.
The picture has no `source`, so it follows the screen's fades but not a palette cycle: HD water does not move.

Like the other form, it writes inside a repository only where git ignores the files, and the same input gives the same
files.

## Battle backgrounds: `[[battle_background]]`

A battle on a pack map is fought before the background of the original map its `palette_like` names: the picture of the
command screen and the landscape of the attack animations (a far layer, and a near layer of ground in front of it). A
pack changes it for the maps it lists, in one of three ways:

```toml
[[battle_background]]
file = "art/hd/battle/ruins-far.webp"   # a PNG or WebP of the layer's size
replaces = "far-earth-plain"            # the id of the HD art's layer it takes the place of
maps = [66, 72]                         # pack maps of this pack

[[battle_background]]
replaces = "near-namek-grass"           # a near layer
hide = true                             # is not drawn: the far layer shows where it was
maps = [66, 72]

[[battle_background]]
like = 2                                # the original map (0 to 47) whose battle background these maps take
maps = [68]
```

- `file` and `replaces`, a picture: while the party is on one of `maps`, Enhanced draws `file` wherever it would draw the
  layer `replaces`. `replaces` is a far layer (`far-...`, 2048 x 2048: 512 x 512 game pixels that scroll and wrap), a
  near layer (`near-...`, 2048 x 1024: 512 x 256, transparent where the far layer shows) or a command screen's picture
  (`cmd-...`, 1024 x 704: 256 x 176).
- `replaces` and `hide`: Enhanced draws nothing for the near layer, for a picture whose place its ground and rocks
  contradict.
- `like`: the maps fight before the original background of that map, on the command screen and in the animations, in
  Classic and Enhanced. A picture or `hide` of such a map names the layers of that background.

The first two change the HD art only: Classic does not change, and neither does an Enhanced picture without HD art. The
game's fades and flashes apply to a picture as to the art it replaces. Paint the same horizon as the layer replaced: on
`far-earth-plain` the sky fills the picture down to about line 1600 (400 game pixels) and the ground the rest. `chapters`
limits an entry, as in the other tables.

Some originals:

| `like` | Background | Layers |
|---|---|---|
| 5 | meadow under a blue sky | `far-earth-plain`, `near-namek-grass`, `cmd-earth-bay`, `cmd-earth-shore` |
| 2 | cave | `far-cave`, `near-cave`, `cmd-cave` |
| 7 | King Kai's planet | `far-kingkai-sky`, `near-kingkai-road`, `cmd-kingkai-hill` |

A scene's `battle <group>, $00` fights before background `$00`, the meadow's command screen, on every map; `battle.with`,
`gravity` and the random battles take the map's.

## Faces: `[[face]]`

```toml
[[face]]
id = 0
hd = "art/hd/faces/goku.png"
```

The face `id` (0 to 255) is the index the party record and the corner portraits use, and the one a message's
`{portrait N}` names. The HD picture is a PNG of 128 x 128 pixels (a face is 32 x 32 game pixels at 4x). The game's own
own faces are 0 to 104 for its units; from 105 on, an index `105 + k` is the portrait of the original's object `k` in its
dialogues and windows (the shop's window shows `116`). A `[[face]]` there replaces that portrait wherever the chapter
shows it, so check what the chapter's messages and shops show before taking an index (a shop can name its own `portrait`,
`shops.md`; `mod-check` refuses a window that shows the face a new unit fights with). In a chapter with a cast (`chapters.md`, "The cast"),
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
- `leader N` (`leader 7`; `N` from 0 to 11): the party's first fighter is character `N`. It redraws the walking figure of
  the field as the one who leads ("Field figures").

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
  is the party fighter whose turn it is and palette 2 the enemy. The enemies of the fourth and fifth slots (groups of
  three to five) are drawn as BG tiles at the two ends of the row, with no OBJ palette: in the formation view the side of
  the screen names them (the fourth slot the left end, the fifth the right one). In every other case no unit is named and
  the variant does not hold: another state of the game, another palette, another BG fighter, an effect, a field figure, and the party side's frames of Vegeta's "I don't want to!". The variant `art` is the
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

A cut variant keeps the margin of the variant it is cropped from ("Pose variants", `margin`) and its other fields
(`chapters`): it is the same window of that picture, grown by the margin. On a side the pose is cut along (the covered
pose has pixels past that edge of the window) the margin is clear, so nothing of the figure shows past the cut, over the
menus for example; the other sides keep what the covered variant has there (a crest, the tips of the boots).

The variant is that window of `of`'s variant (grown by its margin, which is kept on all four sides: a like is no cut), transparent past its edge. A like whose pose is an exact cut of a covered one gives way to the cut. A pose that has a variant of the folder's own already, or an `of`
without one under that condition, is refused. A like whose condition no variant of the folder has (the likes of a chapter
used on a folder that holds one set of its units) is skipped, and the command says how many were. Look at each result: nothing checks that the two poses look alike.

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

### A fighter cut by an edge of the screen

A fighter who flies in or out, is thrown up or falls shows only the part that is on the screen, and the HD art has no
pose for every such part. For a fighter whose unit has variants, a part that touches a side of the screen, starts within
16 lines of its top or reaches line 167 (the menus are below; their sprites are not looked for), and has no art is drawn
from the pose it is cut from, among the poses that have a variant of that unit: the smallest one of its colours that holds it with every
pixel it lacks past that edge. It shows at least 10 % of that pose: a sliver of a few columns too, since only the unit's
own poses are looked among. This comes before the search by shape or by part, which reads the same sprites as a group of
the field too and would draw the sliver from a field group's art (the original borrowed fighter would show). A part
whose exact art has no variant of the unit (the HD pack's art of a cut of the borrowed picture) is read the same way.

In a battle the groups of the field that the same sprites make are drawn from a field picture only by their exact pixels,
never by their shape or as a part of one: an energy ball is as round as the Capsule Corp ship seen from far, and was
drawn as the ship.

The art of a body was captured facing one way (an enemy's body faces left), and a unit that borrows it may face the
other, as a party member does: a part (a cut, a fade's stripes) of a unit with variants is looked for both as it is seen
and mirrored left to right, and drawn mirrored when the mirrored pose holds it. A fade's
stripes that no drawing of the unit holds whole (a frame the HD art has no picture of) are drawn from the unit's drawing
of about their size that holds most of them.

A fighter whose unit has variants is likewise never drawn by shape or as a part from a pose that has none for that unit:
a fade's stripes fit into many poses, and another character showed through them. The stripes span the figure they are
cut from, so the pose of its own that holds them has about their box (at most a quarter and 8 pixels wider and taller):
the two hands of a close-up are big enough to hold the stripes of a standing Vegeta, and were drawn cut in their place.
Where no pose of its own holds them, the game's pixels show.

### Every pose has its art: `xtask mod-art-audit`

```
cargo run --release -p xtask -- mod-art-audit <pack folder> --pack <installed HD pack> [--planes <dir>]
```

For every unit that the pack's variants give art, the command lists the poses it would be drawn in the borrowed
picture's art, and a missing close-up, and fails when there is one. The poses it asks for are those of every group of
battle and gallery poses (a name without its number, such as `gallery-enemy-vegeta-u15`) that the unit has a variant for
at least half of; a variant that always holds covers a pose too, and a variant whose picture is missing does not count.
Run it after `mod-pose-cuts`. A pose the HD art does not have at all is not seen by the command: `mod-pose-check`
finds those ("Poses without art").

It also fails on a variant that is drawn in **another pose** than the one it replaces. It compares the silhouettes at
the game's pixels (with a margin, in the pose's box grown by it, the body in the same place; a picture that is not
that size fails too): what the two share over what either covers. A variant of a pose of the HD pack shares at least half
with that pose's own silhouette; a redrawn costume or hair stays well above that. A close-up is compared, placed as the
game places it, with the figure of the original's plane, and shares at least 0.70 of it (a figure curled on its side
shares about 0.6 of a fighter flying head first at the viewer). The planes come from the ROM: `--planes <dir>` names a
folder with `u<unit>.png` for each unit that has a close-up, each the `plane-idx.png` of the plane its attack shows
(`xtask hd-art m7dump`, or `xtask shots --hd-scale 4 --gaps <dir>` on a frame of the close-up, which writes it to
`<dir>/m7-<key>/`). A unit with no picture there fails; without `--planes` the close-ups are not checked, and the
command says so. The planes are derived from the game: keep them out of git. The check is coarse. It cannot tell a back
view from a front view with the same outline, or see that a head is cut off while most of the figure is in place: look
at each new picture. A pose the HD pack holds without a silhouette (many of its poses numbered 900 and up) is not compared.

A close-up's face matters as much as its outline: the last frames of the attack zoom into the middle of the plane's
figure, so a picture's face sits where the original's does.

### Poses without art: `[[pose_stand_in]]` and `xtask mod-pose-check`

The HD art has no picture for a few poses the battle's scripts use (for most bodies the two-handed strike and the
dive), and a pack's unit may lack a variant for some it has. A stand-in draws such a pose with the art of another:

```toml
[[pose_stand_in]]
key = "64b812f844f15dbf"          # the pose
as = "cac1ba30b7a1f7b6"           # the pose drawn instead
as_mirrored = "08412b7ed408223f"  # that pose mirrored left to right
when = "unit 75"                  # optional
chapters = ["trunks", "androids"] # optional
```

The three keys are those of the poses' pixels, 16 hexadecimal digits, as `xtask hd-catalogue extract` lists them
(`key` and `mirror_key`). Without `when` the entry holds only where the HD art has no picture for the pose. With
`when` (a condition of a pose variant) it holds under that condition whatever art the pose has: for a unit that has no
picture of its own for it. Where a data pack has a pose variant for the art of the pose itself, under a condition
other than `always`, the variant is drawn and the entry is passed over; which poses that is depends on the installed HD
pack, a newer one holding more. The pose seen mirrored is drawn with the stand-in mirrored. The picture is that of the pose
named by `as`, with its variants, drawn whole with its bottom edge and middle on those of the sprites. Only the
Enhanced picture reads the entries.

In a session with stand-ins, a fighter drawn upside down (thrown about) with no art for the pose seen so, whole or
leaving the screen, is drawn from the art of the pose the right way up, turned.

```
cargo run --release -p xtask -- mod-pose-check <pack folder> --pack <installed HD pack>
```

The command decodes from the ROM every pose the battle can use of every unit of the pack's chapters (groups, unit
tables, party and cast) and looks each up as the renderer does. It fails when a pose would show the original's sprite,
or when a unit with pose variants of its own would be drawn as the unit it borrows its picture from. Run it after a
change of a chapter's units or art.

A unit that borrows its picture and has pose variants of its own is asked for every frame of the borrowed set, also the
ones the scripts are not seen to load. A frame it should be let without is written in `pose-exceptions.toml` in the data
pack's folder, with its reason; the file is read by the command alone, and an entry no unit needs fails too:

```toml
[[exception]]
sprite = 48          # the borrowed unit
poses = [22]         # pose numbers of its set
reason = "no script loads it"
```

The command also lists the frames of a borrowed set whose layout names a tile their data does not hold: their pixels
depend on what video memory held, so no art can be looked up for them, and each needs an exception.

It also fails on a pose variant whose picture is not its pose's box grown by its
`margin`, which the renderer would not draw. It does not ask for the parts of a pose that crosses the screen's edge ("A fighter
cut by an edge of the screen") nor for poses seen upside down, which the renderer turns itself.

## Figure size and cuts: `tools/mods/figure-check.py`

A unit that borrows a bigger body's poses must not be drawn as big as that body, and a painting must not end in a
straight edge where it was cropped to its pose's box. Run after `story-art.py`:

```
python tools/mods/figure-check.py check [<pack folder>] [--originals <art store>/class2]
python tools/mods/figure-check.py fit <art folder> [--originals <art store>/class2]
```

`check` reads the `[[pose_variant]]` paintings of the units of the Androids chapter (not the cut poses made from them)
and compares each with its pose's picture in the art store, grown by the variant's margin. It fails on a picture of
another size, on a figure larger
than its unit's share of the frame (`SHARES` in the script: Android 18 `0.85`, Android 19 `0.86`, Android 20 `0.8`,
the Ribbon soldier `0.8`, the Proto Android `0.9`, the Looter `0.77`,
the others `1.0`), on one far smaller than that, and on a cut: a straight edge of 24 art
pixels or so with no dark outline, where the pose's picture has none. A pose that leaves its frame on two sides or
more (a close-up, a strip at the screen's edge) keeps the original's size.

A painting with a margin may reach past its pose's box (hair, a crest), so its box does not say how large the figure is:
its size is the square root of its opaque area over the original's, which fails over `1.15` times the share or under
`0.75` times it. A cut is looked for to the margin's edge too, so hair cut flat there is found. The paintings named in
`tools/mods/figure-redraw.txt` wait for a new picture: their cuts are not failures.

`fit` shrinks the paintings of `<art folder>/variants` that are larger than their share, with the feet on their line
(a pose leaving the frame on one side stays on that side). A painting that fits is left as it is, so it can be run
again. Then make the cut poses again with `xtask mod-pose-cuts` ("Cut poses"). `mod-art-audit` compares a variant with
its borrowed pose's silhouette, so it reports figures of a share under `1.0` as sharing less than half of it.
The tests are `python tools/mods/test_figures.py`.

## Field figures

The figures of the field (the walking figure and the map's objects) are redrawn with the same `[[pose_variant]]`: `art` is
a field object of the HD pack, whose name starts with `field-`, and `when` is `always` or `leader N` (`kaioken` is not
tied to a field figure, and `unit N` never holds for one). With `chapters` the figure is redrawn in those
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
- A frame the HD pack has no art for cannot be redrawn by its name. Its variant names the pose by the key of its pixels,
  `art = "field-key-<16 hexadecimal digits>"`: a figure of the field with no art whose pixels have that key is drawn from
  the variant's picture, which is the sprite's box (in game pixels, times 4) grown by `margin`. It is not mirrored for
  the pose facing the other way, which has a key of its own, and only a data pack's variant can name one.
- `xtask shots ... --hd-scale 4 --gaps <dir>` prints the art name of every figure of a frame (README, "Headless
  reverse-engineering tools").

**The walking figure.** The game has three: Goku, Gohan and Piccolo. The leader does not choose it, and neither does the
order of the party (the Order screen): the map does, and some scenes of the original change it by who is in the party. A
character without one of the three, a cast slot included, therefore needs no walking figure: whoever leads, the game
draws one of the three, unless the pack has the feature `leader_walks` (`features.md`): then the first fighter of the
party chooses it, and a variant with `when = "leader N"` redraws it as him. Without that, a pack map has the walking figure of its `sprites_like` map: Goku with `0`, Piccolo with `5`,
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

Records 16, 17 and 18 start a scene of the original's story when the party walks into them; on a pack map they do not
(`maps.md`, "Objects"), so they can be a pack's people. `examples/story-trunks` redraws them for "The Androids", which has
no Zarbon, Dodoria or Frieza: 16 is a townsman, 17 a townswoman and 18 Chi-Chi (its pose variants of the set
`civilians`). There record 11 is Bulma alone, and 12 and 13 are Kami and Mr. Popo. "The Boy from the Future" has the
same townspeople on 16 and 17 (its Mecha Frieza and King Cold are map props, not records).

## A chapter's own art: `examples/story-trunks`

The pack's faces, object pictures and pose variants are derived from the game's art, so git ignores them (the pack's
`.gitignore`). `python tools/mods/story-art.py <art folder>` copies them into the pack: `variants/` with
`variants/index.json` (a list of `{art, file, set, when}`, each optionally with `chapters` and with `margin`, the art
pixels the picture is grown by on each side of the pose's box, `0` when absent), `faces/150.png` to `155.png` and `159.png`, and
`objects/40.png` to `42.png`, all 128 x 128 pictures with the black frame. It also writes the `[[pose_variant]]` entries at the end of
`pack.toml` again from the index (each with the entry's margin, limited to the chapter). It stops on a picture that is
not its object's box (its picture in the art store, `SSD_DATA_DIR`) grown by the margin. The script copies no map tile: the
HD art of the maps is made from the maps themselves,

```
python tools/mods/androids-map-art.py [--pack examples/story-trunks] [--quality 38] [--textures <textures folder>] [--only <maps>] [--chapter <id>]
```

which composes the outdoor maps from their layouts (`androids-m2t9-maps.py`; `androids-villages-maps.py` and
`androids-end-maps.py` for maps 79, 80 and 83 to 85; `trunks-maps.py` for the first chapter's town, cave and crater, 86, 89
and 90, whose layouts also hold their people and zones; the map files must come out byte for byte as they are) and the insides from their stamps (`xtask mod-map-art --composed`), after deleting each map's old tiles. A tile kept
from an older design would draw roofs where the collision is a street. The pack is refused until the faces, the object pictures
and the tiles are there; a pose variant whose picture is missing is not drawn.

The Androids chapter's art (`faces/160.png` to `185.png`, `objects/medicine.png`, `remote.png`, `parts.png` and `cape.png`,
`stills/*.png` and `props/*.png`) comes from a second folder laid out as the pack's `art/` folder: `python tools/mods/story-art.py <art folder>
<androids folder>`. What that folder lacks is skipped. The faces 172 to 174, of the random enemies (units 115 to 117), are cut
from their close-up variants while the folder has no painted picture of them, and the faces 175, of the shops' clerk, and
176 to 180, of the people of the towns (a farm woman, a city woman, the nurse, a city man, Mr. Popo), from
the townsman's and townswoman's figures (placeholders, Pillow).

The first chapter's stills (26 to 33) that are not drawn yet are written as labelled placeholders by
`python tools/mods/trunks-placeholders.py`.

The walking figures of the fighters who are none of the game's three (`leader_walks`) are made by `story-art.py`, into
`art/hd/walkers`. Without a walkers folder only Vegeta and Tien have one, made from the androids folder's
`field-vegeta-*` and the art store's `field-tien-chiaotzu-*` (`WALKERS`). The optional sixth argument is the walkers
folder, with pictures of our own in `variants/`:

- `field-<name>-<frame>.png`, a whole set numbered as Gohan's walking frames (000 and 006 lying; 001 and 005 from the
  front; 002 and 003 from behind; 007 and 008 side, facing right, and their `m0` facing left; 004, 009 and 011 flying,
  from behind; 010 flying, facing left), for `trunks`, `android16`, `krillin` and `yamcha` (`DRAWN_WALKERS`);
- `field-vegeta-back-a`, `-back-b`, `-fly-back` and `field-tien-back-a`, `-back-b`, `-lying`, for the views Vegeta and Tien
  otherwise take from Gohan's frames (`WALK_EXTRAS`).

A character is redrawn over the frames of the figure he walks as in `leader_walks`, which gives the Classic look and does
not change: Goku's, Gohan's or Piccolo's, each frame by the drawn picture of the same view (`FIGURE_FRAMES`). A picture
stands on the frame's foot line, centred, and one larger than the frame gets a margin. Piccolo's standing view from
the front is a picture apart (`field-fg-a9c8bea3cc`): the game draws it only for a character that has a variant of it, and
Piccolo himself from `field-piccolo-001` mirrored, the other step of the same view. Goku's frames 012 and 013, also
the pictures of a person on the pack maps, are left. A character with no drawing (Chiaotzu) keeps the game's figure.

A frame of a flight, a take-off or a landing keeps its shadow, the original's: apart under the figure, or touching its
feet (`touching_shadow`: an ellipse of near black at the bottom of the frame; the half the feet hide is the other half
mirrored). The foot line is then the figure's, not the shadow's.

**Take-offs, flights and landings.** The HD art has no picture for some frames of the figures: without a variant the game
shows its own sprite, another character's for Goku's two. `story-art.py` gives each such pose a variant by its key
(`FLIGHT_POSES`), and also picks a gesture's picture over Goku's and Gohan's frames that show one (`FIGURE_GESTURES`). Goku's figure has mirrored frames of its own
(`field-goku-000m0`, `005m0`, `006m0`, `011m0`), which get the picture of the frame they mirror (`MIRRORED_FRAMES`).
A character's drawing of a gesture is `variants/field-<name>-<gesture>.png` in the walkers folder; until there is one, a
picture of his stands in (`GESTURES`), turned head down for the dive. Pictures are RGBA on a transparent ground, any
margin around them cut off by the tool. The bottom of the figure goes on the bottom of the sprite's box, centred: the
feet, or in a flight the lowest point of the body. No shadow is drawn: in these frames the game draws it apart. The side
views face left (the tool mirrors them).

| `<gesture>` | View and gesture | Same gesture elsewhere | Stand-in |
|---|---|---|---|
| `takeoff-front` | from the front, off the ground, one knee up | Goku's `field-goku-064` | `001` |
| `takeoff-side` | facing left, upright, leaving the ground, knees bent | `field-goku-011` | `010` |
| `takeoff-back` | from behind, off the ground, one knee up (Android 16) | `field-goku-004` | `011` |
| `fly-up` | from behind, flying away from the viewer | `field-gohan-009`, `011` | `011` |
| `fly-down` | head at the bottom, face to the viewer, legs up | `field-goku-007` | `001` turned |
| `fly-side` | lying level in the air, head to the left | `field-goku-005` | `000` |
| `landing-front` | from the front, arms up, coming down (Gohan's and Piccolo's figures) | the console's frame only | `001` |
| `landing-back` | from behind, arms up (Android 16) | `field-gohan-009` | `009` |

The size to draw them at, in art pixels (that of the character's frame that stands in today):

| `<name>` | `takeoff-front`, `fly-down`, `landing-front` | `takeoff-side` | `fly-up`, `takeoff-back` | `fly-side` | `landing-back` |
|---|---|---|---|---|---|
| `trunks` | 60 x 80 | 60 x 112 | 76 x 108 | 148 x 68 | |
| `yamcha` | 52 x 88 | 68 x 120 | 68 x 116 | 156 x 68 | |
| `krillin` | 44 x 64 | 44 x 88 | 60 x 84 | 116 x 52 | |
| `vegeta` | 44 x 88 | 44 x 88 | 60 x 100 | 132 x 52 | |
| `tien` | 52 x 88 | 52 x 88 | 60 x 100 | 132 x 52 | |
| `android16` | 68 x 112 | 76 x 168 | 100 x 156 | 196 x 84 | 108 x 152 |

A gesture a character's figure does not have needs no drawing: `takeoff-back` and `landing-back` are Piccolo's alone,
`landing-front` is not Goku's.

Tien's pictures from the art store are tidied before they are placed (`tidy`): the redraw's ground was magenta, which his
costume has none of, so a trace of it takes the colours beside it; and the front view loses a faded second drawing of his
lower hand (`STORE_REMAINS`). The tests are `python tools/mods/test_story_art.py`.

The Super Saiyan Vegetas (unit 75, the card's, in "The Androids" and "Perfect Cell"; 131 and 141, who wear him in
"Perfect Cell") take the Super Vegeta's picture for every pose of Vegeta's sets they have none of
(`super_saiyan_beams`): the beams' close-ups and back views (`battle-vegeta-800` and up), the frames of the Final
Buster (the power-up among the lightning, the flight, the face) and the black-haired Vegeta's battle poses. Those pixels
are the black-haired Vegeta's, whose HD art they would be drawn with otherwise; and a fade's stripes or a cut are looked
for among the unit's own poses only ("A fighter cut by an edge of the screen"), so without the battle poses that face
the enemy the stripes of his flash were drawn as a piece of a close-up. A pose a unit has a picture for needs no
`[[pose_stand_in]]` with its `when`, which gives way to the picture. The stand-ins of unit 75 for the Final Buster's
poses are kept for "The Boy from the Future" only, where it has no pictures.

"Perfect Cell" has a third folder of its own, given after the other two: `python tools/mods/story-art.py <art folder>
<androids folder> <cell folder>`. It holds `variants/` with `index.json`, `faces/186.png` to `191.png`, `stills/*.png`,
`props/*.png` and `battle/*.webp` at its top. A pose or figure it draws under a condition takes the place of the one of
"The Androids" in the chapter (the field records 1, 2, 10, 11 and 18 to 23 are its townspeople, children and Cell there,
so its maps cannot use them for anyone else). The script also writes `variants/` entries for unit 130 from those of unit
123, gives units 126 to 129 a front pose of theirs as their close-up, cuts the faces 127 to 129 from the creatures' pictures and object 47's from the still of the computer. The folder's
map textures are used where they are: `--textures` of `androids-map-art.py` and `map-verify.py` takes several folders
separated by commas.

Trunks in the party has two sets. The art folder's (`when` "unit 105", `trunks-ssj-party`, and his close-up) is the
Super Saiyan's: the script gives it to his form, unit 145, and to the Room's phantom (unit 140). His base form, unit 105,
takes the set `trunks-base-party` of an optional fifth folder (`story-art.py <art folder> <androids folder> <cell folder>
<cell 2 folder> <base Trunks folder>`, laid out as the art folder, its cut poses made by `mod-pose-cuts` with the same
`pose-likes.toml`); while the folder is not given or lacks a pose of the Super Saiyan's set, unit 105 has the Super
Saiyan's picture for it, and the script says how many. His battle portrait is the cast's face 150 for unit 105 and face
151 for unit 145.

The script leaves out the drawings of `WRONG_VIEW`, which show a figure from the wrong side (the first Cell's poses of
Frieza's third form 904 to 906 face the viewer and are drawn from behind): the stand-ins of `pack.toml` draw those poses.
Take a name out of the list when its picture is drawn again.

On the first chapter's wasteland (map 64) record 11 is Trunks, so Bulma, who waits there by her plane, is record 18 with a
pose variant of its own (`field-frieza-force-003`, scoped to `trunks`). `story-art.py` makes the picture from the art
store's `field-bulma-000` (`SSD_DATA_DIR`), and places the camp's tents and crates and the plane larger than the art
folder has them (`PROP_SCALE`).

The whole pack is built in this order, the check last:

```
python tools/mods/story-art.py <art folder> <androids folder>
python tools/mods/androids-map-art.py
python tools/mods/map-verify.py examples/story-trunks
```

The extension of "The Androids" adds the field sets `wild` and `country` pieces for the tower and the woods
(`androids-end-stamps.py`), ruins for the `farm` set (`androids-village-stamps.py`), `island`, the painted rooms
`room_kame` and `room_karin`, and `room_store_m`, the country store mirrored for the old town's shop
(`python tools/mods/mirror-room.py room_store room_store_m`). "Perfect Cell" mirrors `room_capsule` and `room_house` the same way for two of Gingertown's emptied homes (`room_capsule_m`, `room_house_m`; `androids-map-art.py` makes their pictures before it composes the maps). The Heavy Robot (unit 122) wears the guard robot's pose
variants recoloured: `python tools/mods/recolor-variants.py <variants folder> --from-unit 116 --to-unit 122 --out <folder>`.
Master Roshi is the field figure of record 34 of map 16, Karin of record 35 and Yajirobe of record 33: touching them
starts no scene of the original. Their own paintings are pose variants of the set `tower-folk`: Roshi
`field-frieza-force-018` and `019` (60 x 76), Karin `012` and `013`, Yajirobe `020` and `021` (60 x 92), each with
`margin = 0`, so a painting has the size of the figure it replaces, feet and shadow where the original's are. The two
frames of a figure are the two front poses it stands in; these objects never turn. Records 31 and 68 share Roshi's
pictures, 32 and 69 Karin's, 65 Yajirobe's, so no map of the chapter may use them for anyone else.

The chapter's `[[face]]` entries give some of the pictures to more than one id (`pack.toml`): the units' ids, for their
portraits in battle, and faces 0 and 59, so that Goku has his Yardrat clothes in the chapter.

## Checking a map: `map-verify.py`

```
python tools/mods/map-verify.py <pack> [--maps 64,65,...] [--out <dir>] [--textures <textures folder>] [--chapter <id>]
python tools/mods/map-verify.py <pack> --stamps <set> [--out <dir>]
python tools/mods/map-verify.py --selftest
```

`--chapter` checks the maps, spots and scenes of that chapter's session. Without it the pack is checked as a whole, or,
where two maps or two scenes share an id, session by session (the pictures of `--out` in a folder for each).

A map's art, collision and spots are made at different times, and nothing in the game ties them together. The tool reads what
the game reads (the map files, the sets' walk tables, `pack.toml`, the triggers, the chapters, the scenes' `gomap`s and the art
tiles; never the layouts) and checks every map that has a `[[map_art]]` entry. It prints a line for each failure (map, cell,
reason) and a summary line for each map, and exits 1 when anything fails. Run it after any change to a map, a stamp, a spot or
the art.

- **C1, extent.** The tiles are exactly the map's block grid, none missing, none extra, each 1024 x 1024.
- **C2, art = map.** The picture of the map is drawn from its metatiles and the set's pictures, as the art is composed, and
  compared with the tiles cell by cell (blurred colour difference, and the edges round the cell). Art kept from an older design
  fails on most cells. A plateau's top may differ here and there, where decor is scattered over it.
- **C3, collision = picture.** A cell is not free on water, sky, rock or forest, or where a prop's opaque picture fills it
  (a tree's canopy included; a doorway and the cell in front of it excepted); plain road, pavement, grass or floor is not a wall
  with no prop near. `--stamps <set>` applies the same rules to every stamp of a set and writes `stamps-<set>.png`, each
  stamp with its walk drawn over it and the suspect cells boxed.
- **C4, spots.** The chapter's start, people, `[[map_prop]]` figures, arrivals (doors into the map, `gomap`s with a visible
  figure), triggers and doors are on open ground the party can walk to (a body of 16 x 16 pixels); no two people share a cell,
  and no two figures (people and figure props that may be on the map at once, by their chapters and flags) overlap by more
  than a fifth of the smaller one's picture;
  a way in is at a doorway or the map's edge, and a building whose doorway is open has a door. A way in holds every cell of
  its doorway (as wide as the door in its highest row), not the ground in front, and no start or arrival is inside a door. A map that scenes load only with
  the figure hidden is judged by its largest ground. A building without an inside takes its `_solid` stamp.
- **C5, picture.** With `--out`, `<id>-check.png`: the art at 32 pixels a cell, walls tinted red (`high_wall` violet), every
  spot marked and named, the failing cells boxed yellow. Look at it: the tool does not judge whether a border looks believable.
- **C6, seams.** For a set whose `ground.json` has `roads`: on the two sides of every border between two cells of a street,
  where the same material lies on both (asphalt, pavement, kerb, paint, as `road-kit.py` lays them out), the art is compared
  line by line. A kerb or a lane mark that does not go on breaks the lines, and a piece of another tone shows in the means of
  the two sides; the limits (`SEAM_*` in the tool) are calibrated on the story pack. Pictures laid over the street (a crater's
  pit, plants) and the pavement's ragged outer edge are not judged.

`--textures` is the folder of the seamless textures a set's `ground.json` names, the same one the art is made with.

A door that leads to another part of the same map joins the two parts' ground. A way in may be drawn by a map prop
(a hatch in the floor, a doorway in a wall): the checker knows those pictures by name. Where the map file holds what its shared HD picture does
not (the stairwell of map 78), C2 lays that prop on the art before it compares.

## Field stamps: `tools/mods/field-stamps.py`

A stamp is a rectangle of 16 x 16 pixel cells (a pavement, a wall, a house front) that a pack map's tile set is made
of (the format is in `docs/re/data/field-tiles.md`, "Proposed pack format"). The script makes the stamps from source art
at 4x:

```
python tools/mods/field-stamps.py <layout.toml> [--out DIR] [--share PAL] [--max-tiles N] [--preview]
python tools/mods/field-stamps.py --self-test
```

The source is any picture whose stamps are rectangles that are a multiple of 64 pixels (a cell at 4x). The layout names
the set, the source and each stamp:

```toml
set = "city"
source = "sheet.png"            # a stamp may have its own
max_tiles = 40                  # optional default cap

[[stamp]]
name = "wall"
rect = [0, 0, 64, 64]           # x, y, w, h in pixels; or at = [col, row] and size = [cols, rows] in cells
row = 2                         # optional: a palette row (2 to 5), or one per 8x8 quarter, row by row
walk = ["wall wall", "free free"]   # optional: one string per row of quarters (all free by default)
ground = "plain"                # optional: plain, raised or water; or one per cell
max_tiles = 8                   # optional cap for this stamp
```

For each stamp the script writes `<name>.png` (the 1x picture: 16 pixels a cell, true colour, each pixel exactly one of
the colours 1 to 15 of its quarter's row, as `ssd_mod::field_set` reads it), `<name>@4x.png` (the HD picture), and for
the set `<set>.pal.toml` (`rows`: the four rows 2 to 5, 16 BGR15 words each), `<set>.toml` (the set: `palette` and one
`[[stamp]]` with `picture`, `hd`, `row`, `walk` and `ground`) and `<set>.report.txt`. `--preview` adds
`<name>.preview.png`, the same picture under another name.

- **Quantising.** A game pixel is the average of its 4 x 4 block, reduced to 15-bit colour. Each 8x8 quarter of a cell
  takes one palette row; the script chooses the rows and builds them (median cut, at most 15 colours a row) from all the
  stamps together, except the rows the layout gives. A `row` list names one row per quarter, row by row over the whole
  stamp. Every row holds 15 colours: the game's row 4 animation is off for a map with a field set. A transparent pixel of the
  source is flattened on black (the report says so).
- **Sharing rows.** `--share <set>.pal.toml` keeps the filled rows of an earlier run as they are and gives them to the
  quarters that fit; the rest use the free rows. Sheets of one set use the same palette this way.
- **The report.** Tiles of each stamp after the dedupe of equal and mirrored 8x8 tiles, the total over the set against
  the 512 tiles of a set, and the colours of each row. The total does not count the game's own blocks that a map also
  uses. The exit code is 1 when the total is over 512, and 2 for a refusal (a rectangle that is not a multiple of 64, an
  unknown walk word, `exit` among them, a row outside 2 to 5, a rectangle outside the picture).
- **Caps.** Detailed art repeats little. `max_tiles` (a stamp's, the layout's or `--max-tiles`) merges the most alike
  tiles of a stamp until it fits, keeping the colours of the stamp's rows. Smooth art, noise and gradients cost the
  most tiles; flat colour and hard edges cost the fewest.

A synthetic sheet (an asphalt street with a lane dash, a kerb, a pavement and a crossing, and a 3 x 3 cell house front
with a roof, two windows and a door, all with noise) needs 40 tiles, 26 of them the house, with no cap: under a tenth of
a set. With `--max-tiles 3` it needs 15 and the house is still readable.

### A chapter's town from AI-drawn sheets: `androids-city-stamps.py` and `androids-city-maps.py`

"The Androids" builds its island city (map 65), its ruined city (66) and the insides of a shop, a ship, a house and a clinic
(120 to 123) on six field sets: `city`, `ruins`, and `room_shop`, `room_ship`, `room_house`, `room_clinic`
(`examples/story-trunks/tiles/`). Seven more sets are made the same way for the maps to come: `rocks` (the wasteland and the
mountains), `cavelab` (Gero's cave and lab), `farm` (the countryside), `lookout`, and three more rooms, `room_goku`, `room_store`
and `room_capsule`, which are the insides of slice 3 (maps 73 to 75: Goku's house, the country store and the capsule house;
`androids-city-maps.py --only rooms3` writes them, the way in and out are the same mat as the city's insides). The sheets are the project's own art (drawn with an image model, not derived from the game): the sets' tables are
tracked, the pictures (`*.png`) are made from the sheets by the tools below and ignored by git, like the HD tiles. Two tools make
them, a third lays the maps out:

```
python tools/mods/androids-city-stamps.py <sheets folder> <work>/<set>-src --set <set> [--designer <folder>]
python tools/mods/field-stamps.py <work>/<set>-src/<set>.layout.toml --out <work>/<set>/out
python tools/mods/androids-city-stamps.py --install <work>/<set>/out examples/story-trunks/tiles/<set> <set>
python tools/mods/layout-to-map.py <layout.json> <set> <map.tmj> [--pack examples/story-trunks] [--render <dir>] [--hd <px>]
python tools/mods/androids-city-65.py [--render <dir>]
python tools/mods/androids-m2t8-maps.py [--only 66,69,72,76] [--render <dir>]
python tools/mods/goku-bed-prop.py <P-goku-bed.png> <out.png>
python tools/mods/androids-city-maps.py <work> examples/story-trunks/maps --only ruins,rooms --preview <work>/preview [--render <dir>]
cargo run --release -p xtask -- mod-map-art examples/story-trunks --composed --map <id> [--quality 38]
```

- **The stamps.** The buildings are cut out of the sheets by rectangles chosen by hand, their grey background removed, scaled to
  whole cells (64 pixels at 4x) and set on a lawn (houses, domes) or a pavement (towers, shops). A building is two stamps with the
  same pictures: `<name>_solid`, the scenery, and `<name>` with its doorway open, used for the four that have an inside. The streets
  are 5 cells wide (asphalt with a sidewalk on each side): the crossing and the roundabout are the sheet's own, the straight pieces,
  the T-junctions and the curves are made from the crossing's arms so that every piece joins the next, and a turning circle and a
  dirt path close the streets. The sea and the insides' dark surround are drawn by the script, with a little noise so that a flat
  colour does not compress to a run of bytes that the pack check takes for the game's. The ruins set has the same streets grimed and
  cracked, the standing buildings with soot, shells, collapsed houses, rubble, fires and craters laid over a stretch of road. The
  ruined buildings, the craters and the rubble are cut out of their sheet's flat grey card (`card_cut`: a flood from the box's border
  over the grey, so that the card, its shadow and its edge go) and laid on the setting's ground; the intact houses and the diner
  take the tone of their ground and fade into it at the edge (`blend_ground`), so that no box shows on a map. `ruin_house_g` and
  `ruin_shell_g` stand on a burnt lawn, `dirt_w` is the dirt track mirrored (the street on the east half), `bushes_3` a belt of
  trees three rows deep.
- **The insides.** Each room is one stamp of 16 x 16 cells cut from a painted sheet (`I-shop`, `I-ship`, `I-house`, `I-clinic`). What
  can be walked on is drawn over the picture in the sheet's pixels (rectangles for the furniture and walls, an ellipse for the round
  ship) and written as the stamp's walk, a value for each 8 x 8 quarter. The door mat is the way out.
- **The budget.** A set holds 512 tiles. Smooth art does not repeat, so every stamp has a `max_tiles` cap in the layout; the HD
  picture of a stamp is never reduced, only the SNES tiles under it. A painted room takes about 470 tiles of its own set.
- **The designer's folder.** `--designer <folder>` also writes, for a designer who lays a map out from the set's stamps, `<name>.hd.png`
  for every stamp (64 pixels a cell, a building as its scenery, doorway shut) and `stamps.json`: a list of `{name, file, cols, rows,
  walk}` where `walk` has one string of `free`, `wall` or `high_wall` words per row of cells (a cell is a wall when half or more
  of its 8 x 8 quarters are; a wall can be flown over, a high wall cannot) and, for a building that can be entered, `doors`, the
  columns of its bottom row. Ground is free; buildings, props, trees, water and cliff faces are walls; the sky and the edge of the
  world are high walls.
- **A map from a layout.** `layout-to-map.py` writes a map from `layout.json`: `width` and `height` in cells (whole blocks of
  16), `pieces` (`{stamp, x, y}`, top left cell) and `spots` (`start`, `attack_square` x y w h, `exit`, `doors` of the places that
  have an inside, `capsules`, `people`, all in cells). It reads the set's table (`tiles/<set>/<set>.toml`), refuses an unknown stamp,
  a piece that leaves the map or covers another and a cell left empty, writes the cells as blocks of `stamp:cell` metatiles, keeps the
  map's other layers (objects, zones, start) and prints the spots in pixels (a cell is 16 pixels, points are the middle of a
  cell; a door is its building's doorway). A building with a twin in the set is scenery (`<name>_solid`) unless one of the `doors`
  is a cell of it. A layout may also have a `terrain` (below). `--render` draws the map at 1x, from the HD pictures and with the walls shaded. `androids-city-65.py` builds the
  island city this way from `tools/mods/layouts/city-65.json` and puts its people and the follower's start where the layout says.
- **Four maps from designers' layouts.** `androids-m2t8-maps.py` builds map 66 (the ruined city, set `ruins`), 69 (Gero's lab,
  `cavelab`), 72 (the old town, `ruins`) and 76 (the Lookout, `lookout`) from `tools/mods/layouts/<name>.json`, the approved
  layouts (the same format as `city-65.json`, plus `arrivals`, `exits`, `story`, `people`, `objects` and `battle_zones` in the spots).
  A map is a whole number of 16 x 16 blocks, so a layout that is not one is set inside a bigger canvas and the empty cells are filled
  with the setting's own surround (trees round the old town, rock round the lab, clouds and sky round the Lookout); the spots move
  with it, and a spot on a tree or a wall moves to the nearest cell the leader can stand on. The script writes the map's people, its
  zones and the follower's start, and prints every spot in pixels for `triggers.toml`, the scenes' `gomap`s and `pack.toml`. The
  `cavelab` set has the rock and steel tops (`rock_top`, `rock_top_s`, `steel_top`) and the lab's doors, stairs and wall faces (below); the
  `lookout` set has the four diagonal corners of the parapet (`rim_nw`, `rim_ne`, `rim_sw`, `rim_se`: the south ones are the north
  ones turned half round with the sea of clouds for sky), the parapet's block (`rim_curb`) and pieces of the sea of clouds (`cloud_b`,
  `cloud_w`, `cloud_w3`, `cloud_s`, `cloud_t`, `cloud_u`). Goku ill in bed (map 73) is a `[[map_prop]]`: `goku-bed-prop.py` cuts the
  bed with Goku in it out of its magenta sheet and fits it over the bed painted in `room_goku`.
- **The maps.** `androids-city-maps.py` (now the insides only; its ruined city is replaced by map 66's layout) lays the maps out in cells: a grid of streets, and
  between them blocks with up to two rows of buildings, each row with a pavement lane in front of its doors; parks, plazas, palms,
  bushes, benches, lamps and planters fill what is left, forest closes the edges and the sea (the invisible wall at the shore) the
  north. The ruined city is the same layout after the attack (`Layout.slot`: a standing building, a shell or a heap of rubble, worse
  towards the east and none inside the arena). The new blocks name `stamp:cell` metatiles; the objects of a map are kept from the file
  being replaced. The walk values come from the stamps. `--preview` draws each map with its walls.
- **The size of the HD art.** `--quality` of `mod-map-art --composed` sets the WebP quality of the tiles (85 when not given). The
  island city and the ruined city (12 blocks each) come to about 3.4 MB at the default, the old town (9 blocks) to 2.5 MB, Gero's lab to 1.1 MB, the Lookout to 0.8 MB and the insides to 0.4 MB.
- **The file size.** A Tiled map file may be up to 1 MiB (`MAX_MAP_FILE_LEN`): a varied map has about 50 new blocks, each one
  a list of 256 metatile names. Every other data file is limited to 32 KiB.

### Terrain kits for natural maps: `terrain-kit.py`

Painted rectangles give stacked bands (a cliff as a strip, a stream in mismatched blocks). The natural sets, `wild` (the
wasteland and the mountains), `country` (the farmland) and `cave` (caves), are therefore built as **terrain kits**, like the
autotiles of classic role-playing games: a designer draws a free-form shape of a terrain as a mask of cells, and
`layout-to-map.py` picks the piece of each cell by its neighbours. The pieces are drawn from seamless textures, not from
sheets (a folder of `X-*.png` pictures of 1024 x 1024 pixels, painted for this):

```
python tools/mods/terrain-kit.py make <wild|country|cave> <sheets folder> <textures folder> <work>/<set>     --pack examples/story-trunks/tiles/<set> --designer <designer folder>/<set>
python tools/mods/terrain-kit.py --self-test
python tools/mods/layout-to-map.py --self-test
```

`make` draws the stamps, runs `field-stamps.py` on them and installs the set into the pack (`tiles/<set>/`: the tracked tables,
the ignored pictures, and `terrains.json`, the kit's table). It writes the designer's folder too (the props as in the other
sets, `terrain.json` and `kit-<terrain>.png`, a sheet of one terrain's pieces).

- **Terrains.** `wild`: base `ground`; `ground2` (cracked earth, patches that break the ground up), `path` (sandy path), `plateau`
  (raised ground with a cliff face). `country`: base `grass`; `dirt` (road), `soil`, `crops` and `wheat` (fields with a thin
  dark soil border), `water` (streams and ponds with grassy banks), `forest` (a dense belt of trees). `cave`: base `floor`;
  `rock` and `rock_low` (rock walls seen from above, with a face 2 or 1 cells tall). Each terrain has a priority `z`: a cell
  belongs to the highest terrain whose mask holds it; the lower one then sees a gap, which shows the base ground. Paths, roads
  and water are 2 or more cells wide: the contour lies inside the cells you mark. The terrain table says which are walls
  (`water`, `forest`, `plateau`, `rock` are walls that can be flown over; the rest are free).
- **The pieces.** A terrain is drawn with 47 pieces ("blob"): each of the 8 neighbours of a cell decides, where a corner counts only
  when both of its sides are in the mask. A piece draws the terrain inside a contour a few pixels inside the cell, with rounded
  corners and a wiggle, and the ground (or the base) in the margin, so two marked cells join along every shared side and a
  neighbour that is not marked is plain base ground. The contour is one function of the pixel's place (a signed distance
  from the 3 x 3 cells around, a wiggle noise that does not depend on the piece), so the pieces join without seams:
  the self-test checks the border of every pair of neighbouring pieces to within two pixels.
- **Raised terrains.** A plateau or a rock wall has a top (the mask) and a face of `face_h` cells (2; 1 for `rock_low`) that is
  added under the mask's southern edge. The pieces are the top (with a lip where the face starts), the face rows with their ends
  and foot, and a shaded crease where a face meets a higher cell at its side. A face needs `face_h` free cells under the top,
  and not another terrain: where there are fewer it is cut short and `layout-to-map.py` says so.
- **Seamless textures.** A texture repeats every `period` cells (3 for `wild` and `cave`, 2 for `country`) and each piece is one
  stamp of `period` x `period` cells, one cell for each phase `(x mod period, y mod period)` of the map position. The resolver
  picks the cell by the position, so the texture runs on across pieces and base. The texture is cut where its edges differ least
  and feathered (the row textures are first scaled to fit their period), with the strongest specks softened. The 1x pictures of
  all the phases of a piece are one picture of flat colours (`lo_source` of `field-stamps.py`), so the phases cost one set of tiles.
- **Props.** Buildings, trees and other props are cut from the sheets with the sheet's grey background removed (and, for the
  wasteland's and the cave's props, the patch of ground they stand on keyed out). Each is a stamp for every phase
  (`<name>~<a><b>`: the walk and the 1x picture of the map, laid on the base texture), and `layout-to-map.py` takes the phase of
  the cell where the prop stands. In the HD art a prop is not its stamp's picture but its **overlay** (`tiles/<set>/<name>.ov.png`,
  made by `make`): the picture with the ground round it cut out, a soft rim of 2 to 4 pixels (a vignette where the prop's own
  patch of grass is as green as the ground, so that no square shows) and a light contact shadow; `compose_hd` of
  `layout-to-map.py` lays it over whatever ground is under the prop (a plateau's top, a road, water), so a prop needs no
  base ground under it. A building with an inside has its scenery twin (`<name>_solid`) as before. A prop over a wall
  terrain stays a wall only if its stamp says so: a bridge over water is free, a stamp over a plateau is the stamp's.
- **Decor.** A layout's `decor` is scenery for the HD art only: `[{"prop": "bush", "x": 20.5, "y": 11, "scale": 0.6, "flip": true}]`
  lays the overlay of a prop (any prop of the set, and `dust`, a soft patch of dusty earth, in `wild`) with its top left corner
  at the cell (x, y), smaller by `scale`, and it has no walk of its own. The plateaus' tops (walls) get shrubs, small stones, a
  dead tree and patches of dust this way (`androids-m2t9-maps.py` scatters them from a seed), so that they are not flat.
- **New props of the sets.** `cave`: `cave_mouth_w` (daylight at a cave's west mouth, drawn), `plates` (steel floor plates) and
  `alarm` (a red warning light), from the `cavelab` pictures. `country`: `bridge` (a plank bridge of 4 x 2 cells, from a sheet
  with a magenta background, laid over the water and the road; all its cells are free).
- **The budget.** Cells: every cell of every stamp is a metatile number, 3760 in all (`wild` uses about 3300, `country` 1900,
  `cave` 2400). Tiles: `wild` 190 of 512, `country` 295, `cave` 111 (props have caps). The report of `field-stamps.py` says so.
- **In a layout.** `layout.json` gets a `terrain`; `layout-to-map.py` resolves it, and the `pieces` (props, buildings) go on top
  (they may cover terrain, not each other, and no cell has to be left empty):

```json
"terrain": {"base": "ground",
            "layers": {"plateau": ["........", "..####..", "..####..", "........"],
                       "path":    ["........", "........", "......##", "......##"]}}
```

  One string a row and one character a cell: `#` is the terrain, `.` is not. A row is as long as the layout is wide (`width`). It
  prints a warning for a face cut short, a prop that covers terrain and a spot that cannot be reached from the start. `--hd N`
  draws the map at N pixels a cell from the HD pictures and overlays (64 is the full size). The HD art of a map of a kit is made
  by `python tools/mods/androids-m2t9-maps.py --art <webp quality>` (the same pictures, with the overlays laid over the ground);
  `mod-map-art --composed` would show each prop on its own patch of ground, so it is not used for them.
- **Test layouts.** `tools/mods/layouts/terrain-wild-test.json`, `terrain-country-test.json` and `terrain-cave-test.json` are small
  maps (48 x 32 cells) that use every terrain of their set, with their borders closed as a map's should be (a belt of cliffs,
  forest or rock).

### A continuous ground for maps of stamps: `ground-blend.py`

Stamps that carry a patch of ground (a house on a square of lawn, a ruin on a square of rubble, a plate on a square of floor)
show hard edges against their neighbours. Every map's ground is a continuous texture, and every object is drawn with an alpha
outline over it. The sets of stamps `city`, `ruins`, `cavelab` and `lookout` get this without changing their stamps (so
the maps' collision and 1x picture stay as they are) from a table, `tiles/<set>/ground.json`:

```
python tools/mods/ground-blend.py overlays <pack> <set>      # writes tiles/<set>/<name>.ov.png of the props
```

- `classes`: the kinds of ground (`pave`, `grass`, `scorch`, `sea`, `marble`, `cloud`...), each with the stamps that are that
  ground and where its texture comes from: `tex` (the stamps' pictures, as a mosaic made seamless), `crop` (a part of a
  stamp's picture), `file` (a seamless picture of the textures folder, `X-clouds.png` for the lookout's clouds) or `gradient`
  (the sky). `period` is in cells; `calm` softens the strongest details; `contrast` flattens a texture that shows its repeat.
- `props`: the stamps that are objects, each with the `mode` in which its patch of ground is cut out: `key` (the colour of the
  picture's rim), `rect` (a plate or panel: rounded corners and a soft rim), `ellipse` (a crater, a fire: it fades at its edge),
  `sky` (a corner of the parapet with sky outside) or `flipv:<prop>` (the alpha of another prop turned over); `ground` names the
  class a prop stands on whatever is round it (a forest belt on grass); `under` lists the stamps that lie under a round thing
  that replaced part of a road (`crater_h0` over the road pieces). A stamp that is neither (roads, cave walls) is laid as it is.
- `roads` (the sets `city` and `ruins`): the streets are painted by `road-kit.py` instead of their stamps' pictures (below):
  `verge`, the class under a track; `hard`, the classes that are paving (nothing grows over the pavement's edge there); `soot`,
  for a burnt town, the light left on the paving, which also gets smudges and cracks.
- `exact`: stamps whose pictures fill their cells and are laid untouched (doorways, stairs, wall faces). The other pieces that
  are neither ground nor props lose the pale frame at their edge.
- `tops`: stamps that are the top of a wall and have no rim in their pictures (`steel_top`): `compose` draws one rim round
  each run of them, none where a top meets another top or an `exact` piece, so a wall reads as one wall.
- `blend`: `sigma` (the width of the soft edge between two kinds of ground, in pixels), `noise` (how wavy it is), `sharp`.

`compose` (called by `androids-m2t9-maps.py --art`) lays every class as a texture over the whole map, takes the class of each
cell from the ground pieces of the layout (the cells of props and roads take the nearest), blends the classes along wavy soft
edges, lays the roads as they are and then the props' overlays. The walk and the 1x picture are the stamps'.

**Streets: `road-kit.py`.** Road pictures cut from different sheets do not join (another tone, kerbs and lane marks at other
rows). So the HD art takes only the shape of each road piece of the layout, by its stamp's name (`road_h3`, `cross`, `tee_n`,
`curve_sw`, `cul_e`, `roundabout`, `avenue`, `road_sbend`, `parking`, `dirt`, `crater_h0`...), joins the shapes into one
mask of asphalt over the map and paints asphalt, pavement slabs, kerb, lane marks and crossings once. A street's asphalt is
1.8 cells wide in the middle of its 5; the avenue is centred 3.5 cells from the left of its 6. The pavement's outer edge gets
an edging stone, which grass, sand or rubble grow over a little; an asphalt that stops on open ground is broken off. The
tones come from the set's `cross` picture, the plants of the roundabout and the avenue from theirs. A new shape of road piece
is a branch of `shape`; `python tools/mods/road-kit.py --self-test` checks that neighbouring pieces join.

### Gero's lab: doors, stairs and walls

The set `cavelab` takes its ways and its walls from drawn pieces of our own (`D:/dbz-build/story-art-cavelab/pieces/*.hd.png`,
64 pixels a cell):

```
python tools/mods/lab-pieces.py [--pack <pack>] [--art <folder>] [--table]   # the stamps' pictures; --table: their entries
python tools/mods/lab-walls.py [--pack <pack>]                              # puts the stamps into the layouts
```

- **The stamps.** `door_w`, `door_n` (4 cells wide, the 2 in the middle open), `door_s` (floor with arrows, the lit gap in
  the wall below), `stair_down`, `stair_up_w`, the faces `wall_face_low` (one row) and `wall_face` (two), the lip `wall_cap`,
  the ends `wall_end_l` and `wall_end_r`, and `wall_face_lamp` and `wall_face_vent`. A two cell wall piece is cut into halves,
  `_a` on even columns and `_b` on odd ones, so a wall of any length joins. `steel_top` is drawn again as a plain slab.
  The 1x pictures are quantised to the set's own palette rows. `androids-map-art.py` makes the pictures before it composes.
- **Where they stand.** `lab-walls.py` changes the layouts of maps 69, 77, 78 and 94 without taking floor from a room: a run
  of two or more partition tops with ground below shows its front, on its own row; where the two rows above are wall too and
  the upper one rock, the face is two rows high and goes up into the rock. Natural rock keeps its top.
- **The hatch of map 78** is in the map of "Perfect Cell" alone (`cell-lab-maps.py` puts `stair_down` into its copy). The HD
  picture is shared with "The Androids", so a `[[map_prop]]` of the chapter draws the stairwell in it.

## Limits

- The HD art of a pack given as a `.ssdpack` zip (map tiles, face pictures, pose variants) is unpacked once into
  `cache\mods\` of the data folder, one folder per pack id, version and zip size, and the Enhanced picture reads it from
  there. The SNES art (faces and everything else) is read from the zip. The files are written to a `.part` folder that is
  renamed once complete and marked, so an unpack cut short is done again at the next start.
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

**The places of the second part of "Perfect Cell"** (maps 99 to 105: the Room, the islands, the rocky coast, the
chapter's Lookout and Kame House) are built by `python tools/mods/cell-place-maps.py [--art <quality>]`, which
`androids-map-art.py` calls. It writes one field set a map (the tables are tracked) from the textures and props of the
chapter's art folder and from the pictures of the earlier sets, then the map file. A way into a building is a stamp with a
`_solid` twin (the doorway) or one of the check's way stamps (`vault_door`, `lab_exit_w`). The haze of the void and the
cliffs of the coast are drawn by `cell_skin.py`, so that `map-verify.py` draws the same picture. Mr. Popo and Master
Roshi are part of the picture there, with a trigger in front of each: in that chapter their frames of the original
show other figures (the note of the empty shop, a boy), and a pose variant cannot be limited to a map.
