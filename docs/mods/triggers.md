# Triggers and talk in data packs

A data pack can start one of its own scenes when the party reaches a place on a map, and it can give the objects of a
pack map their own messages. The scenes are written in the scene language (`scenes.md`), the messages in the messages format
(`text.md`), the maps in the Tiled format (`maps.md`). This page covers the triggers and the talk.

## The manifest

```toml
[[triggers]]
file = "triggers.toml"
```

A pack may name several triggers files. The triggers of all the packs of a set are used together. A `[[triggers]]` entry may
be limited to chapters with `chapters` (`README.md`, "Chapter scope"): the whole file, its triggers, doors, shops and gravity
capsule, is then in their sessions only, and the limits below count one session. A file of a session that names a pack map
the session does not have is refused.

```toml
[[triggers]]
file = "triggers-cell.toml"
chapters = ["cell"]
```

## The triggers file

A triggers file holds one `[[trigger]]` table per trigger. The numbers are decimal.

```toml
[[trigger]]
map = 64                      # 0 to 127: an original map (0 to 63) or a pack map (64 to 127)
rect = [960, 704, 128, 128]   # x, y, width, height in pixels
when = ["flag 3", "not flag 29", "flagx 12", "member 2", "flying"]
scene = 82                    # 0 to 255: the scene to start
```

| Field | Required | Meaning |
|---|---|---|
| `map` | yes | the map the trigger is on, `0` to `127` |
| `rect` | yes | four numbers: `x`, `y`, `width`, `height`, in pixels. `x` and `y` are `0` to `65535`, `width` and `height` `1` to `65535` |
| `when` | no | the conditions, all of which must hold; without it the trigger has none |
| `scene` | yes | the scene to start, `0` to `255`: an original scene or a scene of the pack |

Any other key is an error. An error names the trigger by its number in the file, counted from 1, and the value or the text
that is wrong.

A rectangle holds the leader's position when the position is from its `x` up to, but not including, `x + width`, and from
its `y` up to, but not including, `y + height`. The position is the leader's, in pixels.

### Conditions

| Form | Holds when |
|---|---|
| `flag N` | story flag `N` is set, `N` is `0` to `127` |
| `flagx N` | extended flag `N` is set, `N` is `0` to `2047` (a scene sets it with `flagx.set`) |
| `member C` | character `C` is in the party, `C` is `0` to `11` |
| `flying` | the party is flying (the world map, in flight) |

Each form may be preceded by `not`, as in `not flag 29` or `not flying`. The words of a condition may be separated by any
spaces.

## When a trigger fires

- Each frame, the game checks the triggers of the current map while the party is free: not in a fade, not in a menu, not
  on a town screen, and with no scene running.
- The first trigger of the map, in the order of the set (by pack id, then by the order of the files and the lines), whose
  rectangle holds the leader and whose conditions hold, starts its scene. One scene starts at a time. The frame of the start
  does not run the original's trigger routine of the map, so a second scene does not replace the pack's in the same frame.
- A trigger does not start again while the party stays in its rectangle. It can start again when the party has left the
  rectangle and comes back.
- Every 64th frame the game runs its own encounter check. A trigger that holds on such a frame starts on the next frame.

Two rectangles of one map may overlap. While the party is in both, the first trigger in the order of the set whose
conditions hold starts. While the party stands in the trigger that started, no trigger starts.

## Doors

A door is a rectangle of a map that takes the party to another map, and back. It is a `[[door]]` table in a triggers file,
beside the `[[trigger]]` tables, with the same rectangle and the same conditions. A house, a shop or a cave is a pack map of its
own (`maps.md`, "Interiors"): the outdoor map has a way in, the interior has a way out, and the pack never lists the place
the party returns to.

```toml
[[door]]                       # the way in
map = 64                       # the map the door is on, 0 to 127
rect = [960, 704, 32, 16]      # x, y, width, height in pixels, tested on the leader as a trigger's is
when = ["flag 3"]              # optional: the door opens only when all hold
to = 65                        # the map it leads to, 0 to 127
x = 256                        # where the leader stands there, in pixels, 0 to 65535
y = 248
facing = "up"                  # optional: "down", "up", "left" or "right"
locked_scene = 90              # optional: the scene that starts when the conditions do not hold

[[door]]                       # the way out
map = 65
rect = [200, 400, 112, 40]
back = true
```

| Field | Required | Meaning |
|---|---|---|
| `map` | yes | the map the door is on |
| `rect` | yes | `x`, `y`, `width`, `height`, as a trigger's |
| `when` | no | the conditions, as a trigger's (`flag`, `flagx`, `member`, `flying`, each with an optional `not`) |
| `to`, `x`, `y` | a way in: yes | the map and the leader's place. They go together |
| `facing` | no | the facing the party has there. Without it the party keeps the facing it has |
| `back` | a way out: yes | `true` makes the door a way out |
| `locked_scene` | no | the scene to start when the rectangle holds the leader and the conditions do not |

A door needs `to`, `x` and `y`, or `back = true`, or both. Any other key is an error, and an error names the door by its number
among the doors of the file, counted from 1. A session holds at most 255 doors.

**The rectangle of a way into a building** ends where the doorway ends, not on the ground in front of it. The leader's
position is a point, and the walking figure is drawn round it (8 pixels to each side and about as much above and below).
Walking up, the point stops 3 pixels below a wall, so a rectangle that holds the cells of the doorway opens when the figure
is at the door; one that reaches a cell past them opens from the pavement, to a party that has not touched the door yet.
Where the door drawn on the map's art is not on the walkable cells (a door of half a cell off), make the rectangle as wide
as the drawn door and let it reach 8 pixels below the wall, so that a party walking up into the drawing goes in. (The
original's entrances on the world map have a box of 12 or 16 pixels to each side.) Nobody may be set down inside a door by a
start, a `gomap` or a door's own `to`: such an arrival goes through the door at once.

The party flies over a building entrance, even a locked one, when the destination map has a way out with `back = true`.
Roads between maps with fixed destinations still work in flight. A door that lists `flying` or `not flying` in `when`
uses its own conditions instead. For example, `when = ["flying"]` opens a passage only in the air.

**A way in** keeps where the party goes in from: the map, the leader's exact position, its facing and the door's number (the
number is kept and never read, see below). This return point is part of the mod state, so a save made inside the house keeps it (it is written to the save's `ssd.mods`
sidecar with the extended flags) and a load brings it back. One return point is kept: a way in taken from inside an interior
replaces it, so interiors do not nest. A door between two maps under the open sky that is a way in saves the point too, and a
scene's `gomap` leaves it as it is: a way out taken after a scene has moved the party goes back to that older point. Where a
scene puts the party in a house, give the house a door with a place of its own for the flags the scene sets.

**A way out** (`back = true`) takes the party to the place and facing the last way in saved, and forgets it. Its own `facing`
replaces the saved one. If no way in was taken (a chapter that starts inside a house, an old save), a way out that also has
`to`, `x` and `y` goes there; one that has not does nothing.

**The leader's place.** `x` and `y` are where the leader stands, unlike `gomap`, which takes a place 128 pixels to the left and
120 above. The party must not start inside the rectangle of a way out, or of a way in: put the arrival place beside the
doors.

**The transition** is the original's: the screen fades out, the map loads, the screen fades in, and the game's own map load places
the followers. The walking figure is seen. The map's music follows `music_like` as on any pack map. The party is free again once
the map is loaded.

**One door at a time.** The first door of the map, in the order of the set, whose rectangle holds the leader and whose
conditions hold, acts. A door whose conditions do not hold is skipped, so two doors on the same rectangle can lead to different
places by a flag (`when = ["flag 5"]` and `when = ["not flag 5"]`). A door does not act again while the party stands in the
rectangle it last acted in: a way out that returns the party into the rectangle of the way in does not send it back in (after
a way out the stay is the first door of that map whose rectangle holds the place the party returns to, so a save made with
the doors numbered otherwise, in an older pack or before a pack limited its triggers files to chapters, goes on). Two ways in
of a map may overlap at that place: the party stands in every way in whose rectangle holds it, so none acts until the leader
has left all of them. A door can act again once the party has left the rectangle and comes back. This stay is not saved.

**A locked door.** When the leader is in the rectangle and the conditions do not hold, a door with a `locked_scene` starts that
scene once, until the party leaves the rectangle. The scene is an ordinary pack scene, so the message is `text N` and `end`
(`scenes.md`); it may set a flag, or give an item. A door without a `locked_scene` is just not there while its conditions do not
hold.

**Encounters and scenes.** In a set with triggers or doors, no random battle starts while a scene is on: the encounter
timer stays reloaded, also on the frame a trigger starts its scene.

**Encounters.** A door changes nothing about them: a map has random battles only where its zones say so (`maps.md`, "Zones"),
so an interior with no zone has none.

A door is not an object: it has no picture. The map's art draws the doorway, and the door's rectangle covers the place the
party walks through.

## Points of interest on the world map

While the party flies, the world map is map `0`. A trigger with `map = 0` and the condition `flying` is a point of interest:
flying over its rectangle starts its scene. A scene can show a message first, then move the party to a pack map with the
scene command `gomap`:

```
scene fly_in:
    text 403
    zero $01a1
    gomap $80, 64, 896, 648
    end
```

The `gomap` command takes the byte `$164B`, the map, and the position the original's `go to map` takes: the
party's leader is placed 128 pixels to the right and 120 pixels down from that position, as the original does.
The byte says whether the walking figure is seen on the map the command loads: with bit 7 set (`$80`) it is where the
leader is; with it clear (`$00`) the original puts it 256 pixels to the right, off the screen, which leaves the party out
of a scene's picture. It stays there after the scene ends, until another map load (a `gomap`, a battle's return, a Save
and Continue). A scene after which the player walks therefore loads its last map with `$80`.
A point of interest has no marker on the world map in this version.

## The walking figure

The field's walking figure is Goku, Gohan or Piccolo. A map loads its own (a pack map that of its `sprites_like` map,
`maps.md`). A scene names another one with the original's `poke` of the byte `$01D4`:

| Command | From the next map load on |
|---|---|
| `poke $01d4, $80` | Goku walks |
| `poke $01d4, $81` | Gohan walks |
| `poke $01d4, $82` | Piccolo walks |
| `poke $01d4, 0` | each map loads its own figure again |

The picture changes when a map loads, not at the `poke`: a scene that must show the change at once goes on with a `gomap`
to the place the party is at. The byte is part of the save, so the figure stays after a Save and a Continue until a
scene writes the byte again (the original's own scenes write it too). It changes the figure alone, not the objects'
sprites, and not the party or its leader. A pack with the feature `leader_walks` (`features.md`) chooses the figure from
the party's first fighter at every map load, over this byte.

## Talk on pack maps

On a pack map, an object speaks the message its record gives it: the `message` property of the object in the Tiled map
(see `maps.md`). The original's talk table is not read for it. On an original map the objects speak as before.

## Limits

| What | Limit |
|---|---|
| triggers in a session (all the packs together) | 255 |
| conditions of one trigger | 255 |
| map | `0` to `127` |
| scene | `0` to `255` |
| numbers in `when` | `flag` `0` to `127`, `flagx` `0` to `2047`, `member` `0` to `11` |

A triggers file that is refused stops the pack from loading, and the checks say why. A `[[trigger]]` file may also hold `[[door]]`
tables, and the doors have their own error numbers, `[[shop]]` tables (`shops.md`), and the `[[machine]]` and `[[gravity]]`
tables of the gravity capsule (`gravity.md`), and `[[ladder]]` tables (`trials.md`).

## What this version does not do

- The state that keeps a trigger from starting again is not saved either. After a load, the trigger the party stood in last
  stays quiet until the party leaves its rectangle.
- A point of interest has no marker on the world map.
- A condition can test only the forms above.
