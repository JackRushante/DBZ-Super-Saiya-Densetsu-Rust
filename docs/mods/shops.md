# Shops in data packs

A data pack can make an object of one of its maps a shopkeeper. The party talks to it and the original's own shop opens on the
pack map: the same Buy and Sell lists, the same price box, portraits and messages (in Remastered the HD shop draws them), with the pack's stock and the pack's prices.
The shop is a table of a triggers file (`triggers.md`), beside the triggers and doors, and the money is the game's own.

## The `[[shop]]` table

```toml
[[shop]]
map = 66                                  # the pack map the shopkeeper is on, 0 to 127
object = 0                                # the shopkeeper: its place among the map's objects, from 0
portrait = 175                            # optional: the face of the shop's window
name = "Clerk"                            # optional: the shopkeeper's name in the window
sells = [                                 # what the shop sells, in the order of the Buy list: 10 to 20 objects
    { object = 40, price = 30 },          # an object of the game (0 to 39) or of a pack (40 to 127)
    { object = 41, price = 80 },
    { object = 0,  price = 10 },
    { object = 1,  price = 6 },
    { object = 2,  price = 3 },
    { object = 3,  price = 10 },
    { object = 4,  price = 4 },
    { object = 8,  price = 20 },
    { object = 13, price = 4 },
    { object = 22, price = 15 },
]
buys = [                                  # what the shop buys, on the Sell list
    { object = 50, price = 5 },
]
```

| Field | Required | Meaning |
|---|---|---|
| `map` | yes | the map the shopkeeper is on, `0` to `127`. The check wants it to be a map of the set |
| `object` | yes | the shopkeeper's place among the points of the map's `objects` layer, counted from `0` (`maps.md`, "Objects"); the map must have that many objects |
| `portrait` | no | the face index (`0` to `254`) the window shows instead of the original's; from `105` on it needs a `[[face]]` (`art.md`, "Faces") |
| `name` | no | the name the window gives the shopkeeper instead of the original's, plain text |
| `sells` | yes | the Buy list: 10 to 20 entries, each an `object` (`0` to `127`) of the loot pool and its `price` |
| `buys` | no | the objects of the loot pool the shop takes on the Sell list, up to 24, each with the `price` it pays |

**The stock.** `mod-check` refuses a shop that sells fewer than 10 or more than 20 objects, and a shop that lists, on
either list, an object outside the loot pool: a story or a debug object, of the game or of a pack (`tables.md`, "The loot
pool"). The story pack's shops sell the game's objects at the game's own prices; a pack's object has the price the shop
gives it. The Buy list shows two objects a row.

A price is `1` to `254` Pt, the game's money (zeni). One object may appear in both lists
with a price for each, and may not appear twice in one list. An object of `40` or more must be given by a pack of the set
(`tables.md`, "Objects"). Any other key is an error, an error names the shop by its number in the file, counted from 1, and a
set holds at most 64 shops. The same file may hold `[[trigger]]` and `[[door]]` tables.

## What the player sees

The shopkeeper is an ordinary object of the map, so its picture and place are the map's. Talking to it (A, then Talk) opens the
original's shopkeeper message, with the money window and the choice between BUY and SELL, in the original's words, with the
shop's `portrait` and `name` (or the original shopkeeper's). The object's own `message` property is not used for a shopkeeper.

- **BUY** shows the shop's `sells` in the order the file gives them, each with its picture and its price in the price box.
  Buying takes the price from the money and puts the object in the bag. The original's refusals stay: no money, and a bag of
  24 entries.
- **SELL** shows the bag as the original shows it. An object the shop lists in `buys` is bought at the shop's price; any other
  object that has a price is bought at the original's (the pack object's own price, or the game's). An object with no price (0,
  or a pack object's `$FF`) and one with bit 2 of its attribute byte ("cannot be dropped") are refused in every shop, with the
  original's message for an object that cannot be sold; the HD shop names the object in that line.
- **Leaving** (B) goes back to the pack map, with the party free, as in the original's towns.

Prices are the shop's, not the game's or the object's own: the same object can cost more in one shop than in another, and an
original object has the price the shop gives it. Where the shop does not name an object, the original's price rules stand. The
Item screen of the field, and the shops of the original's towns, never see a pack shop.

## Making a shop

1. Put the shopkeeper on the pack map as an object (`maps.md`): give it a record whose picture suits a shopkeeper and note its
   place in the `objects` layer.
2. Give the pack the objects the shop sells (`tables.md`, "Objects"): name, help, picture, attributes. An object the pack
   buys must not have bit 2 of its attribute byte ("cannot be dropped"): the original's Sell list refuses such an object whatever
   the shop says (`tables.md`, "Attributes").
3. Add the `[[shop]]`, with 10 to 20 objects to sell, to a triggers file named in the manifest, and run `mod-check`.

To put the shopkeeper behind a counter, give the counter's quarters the walk value `counter` (`maps.md`) and stand the
object just behind it: the party walks up to the counter and talks across it.

The window shows face `116` unless the shop names a `portrait`. A new unit `116` with a `[[face]]` of its own would be
drawn there, so `mod-check` refuses that set.

For a shop inside a house, make the house a pack map with a way in and a way out (`triggers.md`, "Doors") and put the shopkeeper
in it. The shop works the same outdoors.

## What this version does not do

- The shopkeeper's words are the original's: a pack cannot give a shop its own.
- The Sell list shows the whole bag; the objects nothing can be paid for are refused when chosen, not left off the list.
- The state of a shop is not saved: a shop is a screen of its own, and the game cannot be saved while it is open.
