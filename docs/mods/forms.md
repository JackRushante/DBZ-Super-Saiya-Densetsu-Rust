# Forms

A form is a card in a fighter's command list that turns him into another unit, as `super_saiyan_card`
([features.md](features.md)) turns Goku and Vegeta into Super Saiyans. Each form is a row of a tables file
([tables.md](tables.md)), so it is limited to the chapters of that file's `[[tables]]` entry, and a pack may have many.

The turn is the Super Saiyan's: the card's turn plays the original's transformation, with no attack and no damage, drawn
with the fighter's own pictures before and the form's after (in the Enhanced look the change, face included,
is where the light bursts, not at the end of the turn), and with the form's own line in place of "I have become a
Super Saiyan!". Like the card's, it leaves out the story's cry for the party's fallen friends, so it is the same turn
with members of the party down. At its end the fighter is the form's unit, with full HP, full KI less the form's `ki_cost`, and his battle
power times `bp_percent`. Everything `super_saiyan_card` says of the form holds too: the commands and pictures are the
form's unit's; each move costs `ki_cost` more and the form ends when the KI is not above the cost (a unit with endless KI
neither pays nor turns back); a charged move ([tables.md](tables.md), "Attack rules") pays its KI and the form's once, on
the turn it gathers, and nothing at the blow; the form ends with the battle, whatever its end, and the fighter is himself on the map;
a fighter who falls is himself when the round is over, with the battle power he had before the battle;
over 16 777 215 the BP needs the wide battle power.

## A row

```toml
[[form]]
id = 1
fighter = 9                 # cast slot 9 (Trunks)
attack = 111                # the card
unit = 133                  # the form
bp_percent = 300
ki_cost = 25
open = 221                  # while extended flag 221 is set
accuracy = 15               # optional, 100 if left out
acts_last = true            # optional
line = 3301                 # optional: a message of the session
over = 2                    # optional: a form over form 2 ("A form over a form")
```

| Key | Range | Meaning |
|---|---|---|
| `id` | 0 to 63 | The row's place: of a fighter's open rows the one with the highest id is his card. |
| `fighter` | `"goku"`, `"vegeta"`, or a cast slot 8 to 11 | Who turns. |
| `attack` | 1 to 254 | The card: the attack of the command that transforms. |
| `unit` | 0 to 254 | The unit he turns into (a pack's new unit needs its row in the session). |
| `bp_percent` | 100 to 1000 | The form's battle power, in hundredths of what he has when he turns. |
| `ki_cost` | 0 to 255 | The KI each move of the form costs besides its own; the turn takes it from the full KI. |
| `open` | `"always"` or 0 to 2047 | When the card is his: always, or while this extended flag is set (`flagx.set`, [scenes.md](scenes.md)). |
| `accuracy` | 0 to 100 | A drawback: the percent of the blows the game lets land that do land. |
| `acts_last` | `true` or `false` | A drawback: the fighter acts after every fighter of both sides. |
| `line` | a message id | The line of the turn, in the battle's window: one page of at most 3 lines of 17 cells, no portrait (a `"narration"` message, [text.md](text.md)). Without it the original's line is shown. |
| `over` | 0 to 63, not the row's own id | Optional: the row is a form over the form of that row, taken from that form's unit ("A form over a form"). |

The fighter's own units are those he may turn from: Goku's 0, 57 and 58 (back in 57, as from a saved game), Vegeta's 80, a
cast slot's the unit of its `[[chapter.cast]]` ([chapters.md](chapters.md)). Their pictures are his before the turn; the
form's pictures are the ones of its unit (a new unit's `sprite_like`). With Vegeta's pictures (unit 80 or 75), the
close-ups of the animation are Vegeta's.

## The card in the list

The image build makes, for each own unit of a fighter with rows, a command list per row: his list with that row's card in
place of the first card (the rows' cards and the `super_saiyan_card` card, with the slot's attribute and factor), the other
cards left out; when the list has no card, the row's card goes at the end (attribute 16, factor 14). It makes one more,
the list without the rows' cards. In the battle the game reads the list of the card that is his at that moment:

- of his rows taken from that unit that are open, the one with the highest id;
- none open: his list without the rows' cards (a `super_saiyan_card` card stays as it was).

So a row with a flag hides its card until the flag is set, and a row may take the place of the Super Saiyan's card (Super
Vegeta below). The list the form's unit has is its own row's ([tables.md](tables.md)); it has no card, unless a form over
that form gives it one.

**The price.** The list shows under KI-USE the card attack's own `ki` ([tables.md](tables.md)), not the row's `ki_cost`:
the menu asks for the larger of the two and the turn takes `ki_cost`. Give the card's attack `ki` equal to the row's `ki_cost`
(and to the `ki_cost` of a `super_saiyan_card` with the same attack), as the story pack does.

## Drawbacks

**Accuracy.** After the game has settled that a blow of the party's fighter in the form lands (a blow, a second strike or
a special attack), the form rolls the low byte of the game's second random seed: it lands when `roll * 100 / 256` is under
`accuracy`, else it is the game's own miss. A counter-attack has no roll in the game: after a dodge, such a form strikes
back only on the same roll, else not at all. At 0 nothing lands, at 100 the game's roll alone decides. Enemies' blows are
the game's.

**Acts last.** The game picks who acts next by the cards' values, then the tie-break byte, then a coin of its first random
seed. With a fighter in such a form in the battle the pick is the same, with him left out while any other fighter of either
side may still act; two of them act at the end in the game's order between them. A fighter who acts last does so even with
a move that is `first` ([tables.md](tables.md), "Attack rules").

## Arriving in the form

`saiyan.next <character>` ([scenes.md](scenes.md)) has the character start the next battle in the form that is his card
when the command runs (its row's unit and `bp_percent`, full HP and KI, no animation and no KI paid), or the open form
over that one ("A form over a form"); with none open, the Super Saiyan of `super_saiyan_card`.

## Refusals

A row is refused, naming its file and id, when a key is out of its range or unknown, an id is given twice, or, in a
session:

- the cast slot is not in the chapter's cast;
- the unit or the attack does not exist (a new one with no row in the session), or the unit is one of the fighter's own;
- the card is the `super_saiyan_card` attack;
- two rows of one fighter have the same unit, or two taken from the same units have the same `open` (both would be his
  card at once) or the same card;
- a row is over a row the session does not have, of another fighter, or over a form over a form;
- two fighters share an own unit;
- the line is not a message of the session, or does not fit the battle's window;
- a list with the card has more than 255 entries.

## A form over a form

A row with `over` is a form the fighter takes from another form of his: its card is in the list of that form's unit, not
in his own. A fighter has one card at a time from each unit, so his own units' card and the card over it never take each
other's place: Trunks has the Super Saiyan's card in his base form, and the Super Saiyan has the Ultra card once its flag
is set.

- **The card.** The rows taken from a unit are those over the form whose unit it is; of them, the open one with the highest
  id is the card in that unit's list, in the place of a card the list has or at its end, as above. Two such rows may not
  open together, and a row over a form may open as the form under it does (`"always"` both).
- **The turn** is the same turn, from the form: the form's pictures before and the new one's after, the row's line, and
  at its end the row's unit, full HP and KI less its `ki_cost`, and the battle power the fighter has in the form times
  `bp_percent`. So the shares multiply: 200 percent and then 300 percent are 600 percent of his own battle power.
- **The form ends whole.** When the KI is not above the cost of a move with the row's `ki_cost`, and at the end of the
  battle, the fighter is his own unit again (the one he had before the first form), with the battle power he had before
  the first turn; he does not go back to the form under it. A move pays the KI cost of the form he is in, not of the one
  under it, and the card over a form asks the menu for its own row's cost.
- **Arriving in the form.** `saiyan.next` takes the card of his own units and, when the card of that form's unit is open
  too, that one: the fighter starts the battle in the form over the form, with both shares of the battle power.
- **Refusals.** The row named by `over` must be a row of the session, of the same fighter, and not a form over a form
  itself (one form over another, not more); the unit must not be one of the fighter's own nor the unit of the form it is
  over; two rows of one fighter never have the same unit, and two rows taken from the same units never have the same
  `open` or the same card.

In the table the row says so in its flag byte (bit 1, and above bit 2 the id of the row it is over), and its own units are
the form's unit; the unit it turns back into is the fighter's.

## Room for later forms

The row's flag byte has bits for acts last and for a form over a form; its other bits, and the row's own units (three
slots, of which a form uses what the fighter has), are kept for later kinds: a form that lasts after the battle, an
animation of its own. A pack without `[[form]]` rows builds the image it built before.

## Example: the story pack

The story pack (`examples/story-trunks`) proves the format in its three chapters. Trunks (cast slot 9, unit 105) is in his
base form, and the Super Saiyan is his card, always (form 2 of `tables.toml` and of `androids-tables.toml`): unit 145, with
the share of the Saiyans' `super_saiyan_card` (200 percent) and its KI cost (none in "The Boy from the Future", 12 a move
in the other two), and its line in `text/forms.toml`. In "Perfect Cell" (`cell-tables.toml`) Vegeta's card becomes Super
Vegeta (unit 132, BP 250 percent, KI 20 a move) from extended flag 220 on, in place of his Super Saiyan card; the Super
Saiyan Trunks gets the card "Ultra" over his form (`over = 2`; unit 133, 300 percent of the Super Saiyan's, KI 25,
accuracy 15, acts last) from flag 221 on. Their lines are in `text/cell-forms.toml`. The Room's ladder
(`scenes/217-room-trials.scene`, `trials.md`) sets both flags when its last trial is won; the cards are Vegeta's and
Trunks' from then on, and the coast's scenes start their fights in the forms (`saiyan.next`: Trunks as Ultra Trunks).
