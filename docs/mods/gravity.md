# The gravity capsule

The original's spaceship has a gravity room: Goku picks a gravity, fights a trial made for it and, on a win, gains levels. A
pack can give a map the same machine, with gravities of its own: the numbers the selector shows, the enemies of each trial,
how strong they are over the party, how many HP they have and how much EXP they pay. The machine uses the original's window
and its keys (in Remastered, the HD window of the ship's own machine); the pack adds no screen.

A machine and its gravities are tables of a triggers file (`triggers.md`), and the machine starts a scene that holds the
scene command `gravity`.

## The tables

```toml
[[machine]]                # an object that starts a scene when it is talked to
map = 66                   # 64 to 127: the pack map the object is on
object = 2                 # 0 to 15: the object's number on the map (the order of the points of `objects`, from 0)
scene = 90                 # 0 to 255: the scene that starts (it holds the `gravity` command)

[[gravity]]                # one gravity of the capsule
label = 100                # 1 to 9999: the number the selector shows ("100x")
group = 120                # 0 to 255: the encounter group of the trial
level = 5                  # -10 to 50: the levels over the party's that the trial's enemies are made for
hp = 400                   # 1 to 65535: the enemies' HP, in percent of what their level gives
exp = 800                  # 0 to 65535: the EXP the trial pays, in percent of what their level gives
```

| Field | Meaning |
|---|---|
| `label` | The gravity's number. The selector offers the gravities from the smallest label to the largest, and the labels of a set differ. |
| `group` | The group of enemies the trial fights: a group of the pack's tables (`tables.md`), or an original one. Several gravities may share a group. |
| `level` | The trial's strength: its enemies are made for the party's level plus this number. The party's level is the mean of its three highest fighters, as in `features.md`, "`enemy_scaling`", and the numbers follow that feature's law: an enemy made for level `T` instead of its own `L` has `q = (T + 5) / (L + 5)` times the HP and KI, `q^3` times the BP, and pays `q^2` times the EXP. The pack does not need `enemy_scaling` for this. |
| `hp` | The HP pool: after the level's scaling, the enemies' HP and maximum HP are multiplied by this percent (`100` leaves them, `400` makes them four times as tough). The most an enemy holds is 65535. |
| `exp` | The EXP: after the level's scaling, what each enemy pays is multiplied by this percent. A fight pays at most 16777215. |

A set holds at most 16 gravities and 32 machines. A table with a field out of its range, a field that is missing, a key that is
not in the list, or two gravities with one label refuses the pack, and the checks name the table by its number in the file.

An example set for a chapter with a party of level 60 (the top gravities are hard, and pay for it):

```toml
[[gravity]]
label = 10
group = 120
level = -5
hp = 100
exp = 100

[[gravity]]
label = 100
group = 120
level = 2
hp = 200
exp = 250

[[gravity]]
label = 500
group = 121
level = 8
hp = 400
exp = 900

[[gravity]]
label = 1000
group = 121
level = 15
hp = 800
exp = 2500
```

## The machine

A pack map's object that a `[[machine]]` table names does not speak its message: talking to it starts the table's scene, the
way a trigger would. The object is an ordinary object of the map (`maps.md`, "Objects": its picture, its place, its shown or
hidden flag, and the `message` its record needs); only what it does when talked to changes. An object that no table names speaks as before.

## The command

```
scene capsule:
    text 410                    # the machine's own words, if any
    gravity won, lost           # the selector, then the trial
won:
    flagx.set 12
    end
lost:
    end
```

`gravity <won>, <lost>` (opcode `$50`) takes two labels, as `battle.lose` does. It runs in three steps:

1. **The selector.** The original's own window opens: the narration box of the gravity room, "Choose the level of gravity
   training", with the number and "x Gravity". Up and down on the pad move through the pack's gravities, wrapping at the ends,
   and the number changes in the window (up to four digits, before "x Gravity", right-aligned in four cells).
   A takes the gravity under the cursor. There is no way out of the window, as in the original.
2. **The trial.** The window closes, and the gravity's group fights as a story battle: its enemies are made for the party's
   level plus the row's `level`, with the row's `hp` and `exp`. A fight that the pack's scene starts cannot be fled.
3. **The end.** A win takes `<won>`, with the EXP paid and the level-ups as after any fight. A loss takes `<lost>` with no Game
   Over, as `battle.lose` does: the party stands up with full HP and KI, those who fell too, and the EXP of the enemies that fell is paid
   (`scenes.md`, "Story battles"). A set without a gravity goes to `<lost>` at once.

The original's trial gives Goku two levels on a win. A pack's trial gives only what the fight pays: the gravity's EXP is the
reward, and the numbers of the table make the top gravities worth it.

## What does not change

- The spaceship's own gravity room, in the original game and in a pack with no gravity capsule, is as it was: the selector
  of the original runs only while a pack's `gravity` command has it open.
- The androids' heal (`tables.md`) does not show its message in the original's trials; it is not changed here.
- No trial is saved: a save taken during the selector or the fight has no trial in it, and a reset forgets one.

## Ladders of trials

Trials played in a set order, with levels as their prize and no selector, are ladders (`trials.md`).

## For the engine

The trial's bytes are in the mod state block at `+0xC0` (`state.md`). The selector is the hook `mod_gravity_select` at
`01:DA96`, the handler `$2D` of the message engine (`docs/re/data/text-engine.md`); the command starts it with a message list in
work RAM at `$7F:FE80` (the narration string `$46` of table 3, then the handler) and puts the original's list pointer back
when the message is closed. The talk to the machine is the hook of `talk.rs` at `03:9AFC`. The trial's numbers are read by the
enemy scaling's two hooks (`01:F7F1`, `1D:8C66`). The data is slot 4 of the triggers family of the image.
