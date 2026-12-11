# Ladders of trials

A ladder is a list of fights played in order, each stronger than the one before, whose prize is whole levels: a place of
training such as the Room of Spirit and Time, where a day is a year. A pack makes one with a `[[ladder]]` table and a
scene runs its trials with the command `trial`. A trial is fought like a gravity of the capsule (`gravity.md`): its
enemies are made for the party's level, and losing it is no Game Over. There is no selector: the scene decides which
trial comes and asks the player what it wants to ask.

## The table

`[[ladder]]` tables are in a `[[triggers]]` file of the manifest, which may be limited to chapters (`README.md`,
"Chapter scope"). A set holds at most one ladder of each number in a session, and a pack may have several ladders.

```toml
[[ladder]]
id = 1                     # 0 to 15: the ladder's number
ki_per_round = 3           # 0 to 255, optional (0): the thin air

[[ladder.trial]]           # the trials in order: the first one is trial 1
group = 170                # 0 to 255: the encounter group fought
level = 0                  # -10 to 50: the levels over the party's that its enemies are made for
hp = 100                   # 1 to 65535: the enemies' HP, in percent of what their level gives
exp = 10                   # 0 to 65535: the EXP the trial pays, in percent of what the level gives
levels = 2                 # 0 to 20: the levels a won trial gives
flag = 225                 # 0 to 2047, optional: the extended flag a won trial sets
```

A ladder has 1 to 16 trials. `level`, `hp` and `exp` mean what they mean in a gravity. Any other key is an error, and
so is a number out of its range.

## The command

```
trial <ladder>, <trial>, <won>, <lost>
```

`<ladder>` is the ladder's number and `<trial>` the trial's place in it, from 1. A trial the session does not have goes
to `<lost>` with no fight.

A scene offers another try by going back to the command, here after its own line:

```
first:
    trial 1, 1, second, beaten
beaten:
    # the scene's line
    jump first
second:
    trial 1, 2, third, beaten
```

- **Lost:** no Game Over. The scene goes on at `<lost>`, and every member of the party stands with full HP and KI.
- **Won:** each fighter gains the trial's levels, the flag is set, and the scene goes on at `<won>`.

A trial takes interludes (`scenes.md`, "Interludes") written right before it; `battle.end` inside one ends the trial as
won or lost, with all that goes with it. The other objectives are not for a trial.

Either way everyone who went in is in the party again, in the same order: the game takes a fighter who falls out of the
party while a battle goes on, and a trial puts him back.

## The levels

The levels are given at the end of the fight by the game's own level-up, with its message for each fighter: HP, KI,
battle power and everything else a level brings are those of the character's rows. They go to every fighter who fought,
those who fell too (they stand up), and to nobody else.

- A fighter stops at his cap: the game's, the level cap of `free_progression` (`free-progression.md`), or the cap of a
  character a chapter casts (at most 100). A fighter at his cap gains none.
- The fight's EXP is paid on top, so an `exp` above 0 can give a level more. A trial whose enemies pay nothing pays 1
  EXP, so that the level-up is run.
- A character with no level rows (a unit's stats alone) gains none.

## The thin air

`ki_per_round` is the KI every standing fighter of the party loses when a round of a trial is over, never going below
0. A unit with `endless_ki` loses none. The KI numbers show it; there is no message.

## A trial for one fighter

A trial is fought by the party as it is, so a trial for one fighter of a pair is run with that fighter alone in the party
(`scenes.md`, "The party of the moment"): the scene puts the other aside with `party.set` before the trial and the
next one in his place. The levels go to the fighters who fought, kept when `party.back` gives the party back.
`examples/story-trunks/scenes/217-room-trials.scene` runs its four phantoms with the pair, then Trunks alone against
Vegeta (trial 5) and Vegeta alone against Trunks (trial 6).

## For the engine

The data is the family `ladder` (40) of the image, one slot a ladder. The command is `$56`. A trial uses the capsule's
trial bytes (`+0xC0`, `state.md`) under a phase of its own, and `+0x56` and `+0x57` for the air and the levels. It adds
no hook: the air acts at `05:855D`, where a round ends, and the levels at `05:8DE2`, where the end of a battle reads
its result, by raising each fighter's EXP to the start of the level to reach before the game pays and checks it. The
party is kept before the fight as `battle.with` keeps it.
