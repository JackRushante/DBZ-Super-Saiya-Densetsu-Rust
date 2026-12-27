<p align="center">
  <img src="docs/media/banner.png" alt="Dragon Ball Z: Super Saiya Densetsu - Classic and Remastered, rewritten in Rust" width="100%">
</p>

<h1 align="center">Dragon Ball Z: Super Saiya Densetsu<br>SNES Decomp / Classic / Remastered, Rewritten in Rust</h1>

<p align="center">
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-blue.svg"></a>
  <img alt="Platform: Windows x64 and Android" src="https://img.shields.io/badge/platform-Windows%20x64%20%7C%20Android-lightgrey.svg">
  <img alt="Rust 2024 edition" src="https://img.shields.io/badge/rust-2024%20edition-orange.svg">
  <img alt="Bring your own ROM" src="https://img.shields.io/badge/ROM-bring%20your%20own-red.svg">
</p>

> [!WARNING]
> **Yes, this project is AI-assisted. Heavily.**
> It was built with AI and tool assistance from start to finish, and I, the owner, didn't write a single line of
> the code myself. I steered it, tested it, played it to death and made every call. If you're about to drop the
> tired old "AI slop" line, go right ahead: I honestly don't give a fuck. Everyone else, just enjoy it. Fork it,
> open issues, propose fixes and features.

A from-scratch Rust rewrite of *Dragon Ball Z: Super Saiya Densetsu* (SNES, 1992), the card-battle RPG
of the Saiyan and Frieza sagas. It runs **your own copy of the game** three ways: **Classic**, the original
game exactly as the cartridge plays it, verified frame by frame; **Recompiled**, the same game with its 65816
machine code translated to Rust by a static recompiler that runs on your machine; and **Remastered**, a modern
way to play it: AI-assisted, hand-curated HD art faithful to the original and to the anime, 16:9 widescreen,
HD text, new menus, a 60-slot bag, cheats, fast-forward and save states.

> [!IMPORTANT]
> **Disclaimer.** This is an unofficial fan project. It is **not affiliated with, endorsed by or sponsored by
> Bandai Namco, Toei Animation, Shueisha or Bird Studio.** *Dragon Ball*, *Dragon Ball Z* and all related
> names, characters and artwork are trademarks and works of their respective owners.
>
> - **No ROM, no copyrighted code and no original assets are distributed** here or in any release. The
>   repository contains only original code and tools that read **your own ROM at run time**.
> - **You must own the original cartridge and dump your own ROM.** Do not ask for ROMs; none will be shared.
> - Non-commercial use only. The software is provided "as is", without warranty of any kind.
> - Rights holders: if you believe something here infringes your rights, open an issue on this repository and it
>   will be handled promptly.

## Contents

[Story chapters](#story-chapters) ([The Boy from the Future](#the-boy-from-the-future) -
[The Androids](#the-androids) - [Perfect Cell](#perfect-cell) - [Playing a chapter](#playing-a-chapter)) -
[Help wanted](#help-wanted-try-it-and-tell-us) -
[Features](#features) - [Comparison gallery](#comparison-gallery) - [The new menus](#the-new-menus) -
[Getting started](#getting-started) - [Building from source](#building-from-source) - [How it works](#how-it-works) -
[Testing](#testing) - [Known bugs](#known-bugs) - [Roadmap](#roadmap) - [FAQ](#faq) - [Credits](#credits) -
[License](#license)

## Story chapters

The original game ends after Namek. **Story chapters** carry the story on from there, through the sagas the cartridge never
reached. Each chapter is a data pack for the Remastered mode with its own maps, towns, shops, people, enemies, story fights,
dialogue, drawn story pictures and saves. Classic is never changed, and a chapter **only ever reads your main-story saves**.

All three chapters come in one file, **`story-trunks.ssdpack`**, on the [Releases](../../releases) page. You do **not**
need to finish the game, and each chapter can be played without the others.

### The Boy from the Future

<p align="center">
  <img src="docs/media/trunks-01-field.png" alt="The wasteland where Frieza's ship lands" width="49%">
  <img src="docs/media/trunks-02-dialogue.png" alt="Trunks speaks" width="49%">
  <img src="docs/media/trunks-03-battle.png" alt="The fight against Frieza's last army" width="49%">
  <img src="docs/media/trunks-04-ssj.png" alt="Goku's Super Saiyan test against Trunks" width="49%">
</p>

About a year after Namek, a huge ki falls toward Earth: Frieza is back, rebuilt as a machine, with his father King Cold and
an army. The Z fighters fly to the wasteland where the ship lands, fight through the vanguard, and watch a young man with a
sword do the impossible. Then they wait for Goku, who comes home from Yardrat, and the stranger takes him aside.

- A wasteland map of its own, with plateaus, paths, craters and a rope bridge, and Frieza's soldiers in random battles.
- Story fights against the vanguard, Mecha Frieza and King Cold, and **a Super Saiyan test you play yourself**: Goku against
  Trunks, with the Super Saiyan card.
- Trunks as a playable fighter with his own moves, portraits and battle poses.
- The party starts at **level 48**.

### The Androids

<p align="center">
  <img src="docs/media/androids-01-city.png" alt="The island city on May 12" width="49%">
  <img src="docs/media/androids-02-still.png" alt="A story picture with its dialogue" width="49%">
  <img src="docs/media/androids-03-battle.png" alt="A fight against the Androids" width="49%">
  <img src="docs/media/androids-04-lab.png" alt="Doctor Gero's laboratory" width="49%">
  <img src="docs/media/androids-05-shop.png" alt="A shop in town" width="49%">
  <img src="docs/media/androids-06-kame.png" alt="Kame House" width="49%">
  <img src="docs/media/androids-07-karin.png" alt="Karin's Tower" width="49%">
  <img src="docs/media/androids-08-gravity.png" alt="The gravity room" width="49%">
</p>

Three years after Trunks' warning, on May 12, the Androids arrive. The story starts in an island city and follows the series:
Goku's heart disease, Vegeta's return as a Super Saiyan, the chase into the mountains, Doctor Gero's lab, Androids 17, 18
and 16, the ruined towns on their trail, Kame House, Karin's Tower, Piccolo and Kami at the Lookout, and an empty time
machine in the woods.

- **About thirty new places**: streets and parks, mountain passes, caves, three floors of Gero's lab, farms and ruined
  villages, Kame House, Karin's Tower and the Lookout, and houses, shops and a clinic you can walk into.
- **Shops, capsules and finds** in the open, a clinic that heals the party, and a **gravity room** with trials from 10 to
  1000 times gravity.
- **Story fights** against the Androids (some can be lost and the story goes on), **Super Saiyan turns** for Goku and
  Vegeta that cost KI on every move, a fusion, Androids that absorb ki, and an **optional boss** deep in the lab.
- **Drawn story pictures** at the key moments, with the dialogue over them.
- Vegeta and Trunks join on the way. After the end the party stays on the field and can walk every map again.
- Nobody starts below **level 60**: start fresh, or bring the levels of a main save or of your first chapter's save.

### Perfect Cell

<p align="center">
  <img src="docs/media/cell-01-gingertown.png" alt="Gingertown, emptied" width="49%">
  <img src="docs/media/cell-02-embryo.png" alt="The embryo under Doctor Gero's lab: a story picture with its dialogue" width="49%">
  <img src="docs/media/cell-03-basement.png" alt="The basement of Doctor Gero's lab" width="49%">
  <img src="docs/media/cell-04-room.png" alt="The Room of Spirit and Time" width="49%">
  <img src="docs/media/cell-05-trial.png" alt="A trial in the Room: Vegeta against a phantom of Android 19" width="49%">
  <img src="docs/media/cell-06-super-vegeta.png" alt="Super Vegeta" width="49%">
  <img src="docs/media/cell-07-final-flash.png" alt="Super Vegeta's Final Flash against Cell" width="49%">
  <img src="docs/media/cell-08-perfect.png" alt="The perfect Cell" width="49%">
</p>

Four days after the Androids woke, something else is hunting. Whole towns are found empty, with the clothes left on the
ground. The story follows the series: Piccolo against Cell in Gingertown, the embryo under Doctor Gero's lab, Vegeta in the
storm, the airfield town, the Room of Spirit and Time, Android 17 and Android 16 on the islands, Super Vegeta's pride, and
the perfect Cell, who announces his tournament.

- **New places**: Gingertown, Gero's basement, a canyon in the storm, the airfield town, the Room and the white void
  around it, the islands and the rocky coast. The Lookout is larger.
- **Cell in his three forms**: he changes form in the middle of a battle, his tail takes HP and KI, and his Solar Flare
  costs the party a turn. The story plays scenes inside the fights.
- **You play the Room**: Vegeta and Trunks go in as a pair, for a ladder of trials against phantoms of old enemies, and
  come out with new cards, **Super Vegeta** and **Ultra Trunks**.
- **The party of the moment**: the story hands you its fighters. Piccolo alone, **Android 16** against Cell, Tien and his
  Kikoho, Vegeta alone.
- **New moves**: Final Flash, Big Bang Attack, Kikoho, Hellzone, Hell's Flash.
- **Drawn story pictures** at the key moments, with the dialogue over them.
- Nobody starts below **level 72**, and no chapter has a level cap. After the end the party stays on the field.

### Playing a chapter

You need the Remastered mode, [`hd-pack.zip`](#getting-started) installed, and **`story-trunks.ssdpack`** (do not unzip it;
on Android keep it in the **Download** folder).

**Buttons.** The steps name the game's buttons. On Android they are the touch buttons of the same name. On the Windows
keyboard **A** is the `X` key, **B** is `Z`, **X** is `S`, **Y** is `A`, **R** is `W`, and the d-pad is the arrow keys. A
gamepad works too (SNES layout by position).

<p align="center">
  <img src="docs/media/dp-01-title.png" alt="The title: Y opens Data packs" width="32%">
  <img src="docs/media/dp-02-list.png" alt="The Data packs screen with the three chapters" width="32%">
  <img src="docs/media/dp-03-start.png" alt="Start this chapter?" width="32%">
</p>

**Install it and start** (from the title screen; no game has to be started or loaded):

1. On the title press **Y**: the strip at the foot says *Y Data packs*. On Android you can also tap **MENU**, then
   **Data packs**.
2. The cursor is on **Install a pack...**: press **A** and pick `story-trunks.ssdpack`. On Windows pick it in the file
   window; on Android pick it from **Download** in the system's file picker. If you had an older copy of the pack, this
   replaces it.
3. The pack comes switched on. Under **Chapters**, move to the chapter you want (**The Boy from the Future**,
   **The Androids** or **Perfect Cell**) and press **A**.
4. *Start this chapter?* asks where the levels come from:
   - **New start** (**A**): the party at the chapter's level (48, 60 for The Androids, 72 for Perfect Cell). No save is
     read.
   - **From a saved game** (**Right**, then **A**): pick one of your main saves, or the save of another chapter. Each
     fighter takes their levels, EXP and battle power from it, raised to the chapter's level where they are lower. Items
     and money are the chapter's own. The save is only read.

The game restarts once, straight into the story. Press **A** to read.

**Coming back.** The game always opens on the main story, also after Android closed it during a chapter. On the title press
**Y** (*Data packs*), **A** on the chapter, **A** on **Continue**: the chapter resumes from your last save inside it (**A**,
**Menu**, **Save**; use the first slot), or from its beginning if you never saved there. **Start again**, in the same box,
replaces the chapter's save after a confirmation.

**Leaving.** In a chapter, open **Data packs** from the map (on Windows **A**, **Menu**, **Options**, **R** once, **Up**
once, **A**; on Android tap **MENU**, then **Data packs**), choose **Main game** at the top of *Chapters*, press **Left**
once (from *Cancel* to *Go*), then **A**: the game restarts at the main story's title.

**The end.** When **The Boy from the Future** ends, the game goes back to the chapter's last save and shows *Chapter
completed!*. When **The Androids** or **Perfect Cell** ends, the party stays on the field: save to keep the finished
story. A finished chapter has a tick in the list.

Each chapter keeps its battery save, save states and per-slot options and cheats in its own folder
(`saves\chapters\<chapter>\`), with the automatic copies of its saves. Your main-story saves are never touched.

## Help wanted: try it and tell us

**Play the chapters and [open an issue](https://github.com/JackRushante/DBZ-Super-Saiya-Densetsu-Rust/issues/new/choose).**
What you find shapes the next chapters.

- **Bugs:** say the version, the platform (Windows or Android, and the device), the mode (Classic or Remastered) and the packs
  that were on, then what you did and what happened. Add a screenshot. On Windows, **F12** at that moment saves a `.png` and,
  beside it, a `.ssdstate` that reproduces the moment exactly (in `Pictures\DBZ SSD Recompiled\`; zip the state to attach it).
- **Ideas and improvements:** difficulty, pacing, dialogue, the maps, what you would like in the next chapter.

**Contributions are welcome too:**

- **New chapters and packs.** A story is data, not game code: start with
  [Writing a story chapter](docs/mods/writing-a-chapter.md) and the [pack format](docs/mods/README.md).
- **Code:** fixes and features, see [`CONTRIBUTING.md`](CONTRIBUTING.md).
- **Art:** character poses, portraits, map art, story pictures. **Pictures made with fal.ai or any other image generation
  tool are very welcome**, as is art drawn by hand, and sprite sheets of your own make a good base for new HD fighters. To be
  usable, a picture must:
  - be a **PNG** (map tiles and props may be WebP) at **4 times** the game's resolution, transparent around a figure;
  - have the **size the docs ask for** ([art.md](docs/mods/art.md)): a portrait is 128 x 128; a battle pose has the canvas of
    the picture it replaces, grown by a `margin` on each side (a multiple of 4, up to 96), in the **same pose** with about the
    same silhouette (a field figure follows the same size rule); a map tile is 1024 x 1024; each side of a map prop is a
    multiple of 4, up to 2048 ([chapters.md](docs/mods/chapters.md#props-on-the-map-map_prop)); a story picture is
    1024 x 896;
  - be yours to share, and be released under **CC BY-NC-SA 4.0**, the licence of the project's art
    ([`LICENSE-ART.md`](LICENSE-ART.md)). By sending it you agree to that licence.

  Attach your pictures to an [art contribution issue](https://github.com/JackRushante/DBZ-Super-Saiya-Densetsu-Rust/issues/new/choose).
  **Never attach the ROM or anything taken from it** (graphics extracted from the game included).

## Features

### Classic: the original game, verified

The original game, as the cartridge plays it. The SNES core is a vendored copy of the open-source
[jgenesis](https://github.com/jsgroth/jgenesis) emulator (GPL-3.0) with a few documented patches; around it is
a window, input, audio, save states and a debug panel.

*How it works.* The original 65816 code runs in the core while Rust routines are hooked at the same addresses.
Every routine is checked against the original code call by call, and whole recorded play sessions
(28 reference *replays*: six full sessions of exploring, flying, shopping and fighting, and twenty-two story and secret scenes with the bosses and both endings) are run in
**lockstep**: a machine whose routines are Rust next to a pure one, which must agree at every
synchronisation point. A second check, `standalone-diff`, runs the two free, fed only the controller of the
replay, and compares registers, work RAM, video RAM, palette, sprites and the save RAM after **every frame**,
which is how the game ships. Nothing in Classic mode is allowed to differ.

### Recompiled: a static 65816 to Rust recompiler

A recompiler (`crates/ssd-recomp`) reads the machine code of your ROM and writes Rust: one function per
function variant (entry address and register widths): about 1,100 of them (11 MB of Rust) from the symbols
file and the static call graph alone, about 2,900 (24 MB) when execution traces of the game are added. Every
memory access goes through the core's bus and every bus cycle is charged as the hardware spends it, so the
generated code keeps the original's timing. Where it cannot follow the code (computed jumps without a known
target, interrupts, code in RAM) or where a timing event is due, it hands control back to the original code and
takes it again as soon as it can.

*How it works.* `cargo run --release -p xtask -- recompile` writes the generated source to `.work/recomp/` on
**your** machine from **your** ROM; it is never shipped, never tracked, and the build scripts
([below](#building-from-source)) do all of it for you. The result is checked by the same lockstep and
`standalone-diff` runs, a frame-by-frame comparison against the interpreter, and a differential fuzzer that
mutates saved machine states and compares each generated function with the original instruction by
instruction.

### Remastered: a modern way to play it

Remastered is the *Enhanced* mode, a set of named differences from the original that never touch Classic.

- **HD art** for the portraits and faces, the fighters' poses and the battle effects, the field sprites, the
  field maps, the battle backgrounds, the title and story pictures, the cards and the Mode 7 flights: AI-assisted,
  hand-curated art, faithful to the original and to the anime, drawn at 4 times the original's resolution.
  *How it works:* from your ROM the game builds an index of every graphic by a hash of its data; the art is found
  by that hash wherever the game shows it, and drawn in place of the original pixels, keeping the game's priorities,
  transparency, fades and colour effects. A palette the art was not made for (a flash, a fade, another hue of the
  same cave) recolours the art as it recoloured the original. The art is a separate download
  ([`hd-pack.zip`](#getting-started)); the game builds its HD data from it and your ROM on the first launch.
- **HD text.** The game's text is redrawn from a clean anti-aliased font at the picture's resolution, in the
  colours the game uses for it, including the title, the intro and the credits.
- **16:9 widescreen.** The picture is 372 pixels wide instead of 256. The field shows the map beyond the
  original's window (the map is looked up from the game's own data, so every wall and path stays where it was),
  a Mode 7 flight shows more of its plane, and battles, cutscenes, interiors and the title keep their composition
  with black at the sides.
- **Soft shadows.** The game's hard pixel-block ground shadows become soft ellipses of the same size and place.
- **Card tooltips.** In a battle the card under the cursor says what its kanji means (for instance "Kami / God").
- **Enhanced menus:** the field command window, the Menu list, the Zeni window, the corner portraits with HP and
  KI bars, and the **Item screen** are redrawn in the original's style at 1280x720. The bag has **60 slots and
  stacks of up to 99**, with the story's objects pinned at the top; a **Cheats** screen lets you change the rules
  of the running game, and an **Options** screen holds the difficulty, gameplay, video, audio, controls and
  accessibility settings (see [The new menus](#the-new-menus)). *How it works:* the original menus keep running unseen
  underneath and perform every consequence; the new screens only press the original's buttons, so the game's rules
  stay the original's.
- **Data packs.** Mods and [story chapters](#story-chapters) are single files, installed, switched on and started from
  the title screen (**Y**). A **music pack** can give the title and the story's moments recorded tracks of your own
  ([Your own music](#your-own-music)). See [Mods](#mods) and [Writing a story chapter](docs/mods/writing-a-chapter.md).
- **Fast-forward and save states.** Tab cycles the speed x1, x2, x4, x8; F5 and F9 save and load a state in one
  of four slots (every key can be remapped in Options). In Remastered, loading a state never takes your saves back to
  older ones. The debug panel (F1) shows the routines, memory and a
  debugger, and records and verifies replays.

## Comparison gallery

Classic on the left, Remastered on the right. The frames come from the project's reference replays;
[`tools/gallery/`](tools/gallery/) lists exactly which frame or script makes each picture and regenerates them
from your own ROM.

| Classic | Remastered |
|---|---|
| ![Title, Classic](docs/media/cmp-01-title-classic.png) | ![Title, Remastered](docs/media/cmp-01-title-remastered.png) |
| ![Flight, Classic](docs/media/cmp-02-flight-classic.png) | ![Flight, Remastered](docs/media/cmp-02-flight-remastered.png) |
| ![Field, Classic](docs/media/cmp-03-field-classic.png) | ![Field, Remastered](docs/media/cmp-03-field-remastered.png) |
| ![Dialogue, Classic](docs/media/cmp-04-dialogue-classic.png) | ![Dialogue, Remastered](docs/media/cmp-04-dialogue-remastered.png) |
| ![Command menu, Classic](docs/media/cmp-05-command-menu-classic.png) | ![Command menu, Remastered](docs/media/cmp-05-command-menu-remastered.png) |
| ![Battle cards, Classic](docs/media/cmp-06-cards-classic.png) | ![Battle cards, Remastered](docs/media/cmp-06-cards-remastered.png) |
| ![Menu list, Classic](docs/media/cmp-07-cheats-classic.png) | ![Cheats screen, Remastered](docs/media/cmp-07-cheats-remastered.png) |
| ![Battle command, Classic](docs/media/cmp-08-battle-command-classic.png) | ![Battle command, Remastered](docs/media/cmp-08-battle-command-remastered.png) |
| ![Attack, Classic](docs/media/cmp-09-attack-classic.png) | ![Attack, Remastered](docs/media/cmp-09-attack-remastered.png) |
| ![Porunga, Classic](docs/media/cmp-10-porunga-classic.png) | ![Porunga, Remastered](docs/media/cmp-10-porunga-remastered.png) |
| ![Story scene, Classic](docs/media/cmp-11-story-classic.png) | ![Story scene, Remastered](docs/media/cmp-11-story-remastered.png) |
| ![Ending, Classic](docs/media/cmp-12-ending-classic.png) | ![Ending, Remastered](docs/media/cmp-12-ending-remastered.png) |

## The new menus

They exist in the Remastered mode only (`Play Remastered.bat`, or `--mode enhanced`). While one is up, the keys
belong to it; the game gets no button until the original draws a message or a screen of its own.

| Key | Action |
|---|---|
| Arrow keys | move the cursor |
| X | confirm (a Cheats row: change its choice) |
| Z | back |
| Q / W | change the bag's tab (All, Allies, Tools) |

**Field command window and Menu list.** X on the field opens the command window (Talk, Look, Fly, Item, Menu; in a town there
is no Fly, and in flight it is Land, Item, Menu), with a help window. The Menu list
holds Cards, Status, Order, Text, Save, **Cheats** and **Options**. The corner
portraits show each fighter's HP and KI bars, and a Zeni window shows your money.

**Item screen.** A bag of **60 slots** with up to **99 units per stack**, in two columns with `x NN` counts, three
tabs (All, Allies, Tools), the object's picture, its Pt price and its help text. Use takes one unit at once and
hands over to the original's own use window and messages, the same on the map and in battle; Drop asks Yes or No
and drops one unit. The Dragon Balls and
the story's objects are pinned at the top and cannot be dropped, and a full bag refuses what it is offered, with a
notice. The bag lives in `saves/ssd.bag` beside the battery save, one per save slot. The battle's Item screen keeps
the original's look.

**Shop.** A on an object you can trade more than one of asks how many: Left and Right change the number by one, Up and
Down by ten, and the window shows the Zeni you get or pay and what you will have. A trades them all at once, B goes back.

**Cheats.** Up and Down choose a row, Left and Right (or X) cycle its choices, X on *Reset all* turns everything
off. Rows: damage dealt x1/2 to x10, defence x1/2 to x10, EXP x1 to x10, **Always drop** (the enemies you beat always
leave the items they can leave, which in the original is a matter of luck; those with nothing to leave still leave
nothing), Z cards (off, attack, defence, both; for the whole party or one character), maximum zeni, zeni gained (x1 to x10, from selling and from the story; a battle
pays no zeni in this game, unless you turn on *Zeni from battles* in the Options), endless items, an **item spawner** (any object into the bag, with its description and how many;
story objects such as the Dragon Balls and the Dragon Radar are red and ask before they are added, since they can break
the story: save first), random battles on or off, how often they come
(x1/4 to x4), enemies per battle (x1/2 to x3) and enemy power (x1/2 to x5). An "On: N" box counts what is active.
Fights that the story expects you to lose (today Nail against Frieza) **suspend the battle cheats**: the screen says
"Cheats off for this fight" for about two seconds and "Cheats back on" on the map. Each save slot keeps its own
cheats, and a save made with a cheat on shows a CHEATS badge in the slot lists. Cheats act in the running game only
and are never part of Classic.

**Options.** Seven pages, chosen on the left (L and R change page); each says whether it is saved with the game or
kept for this PC. *Reset this page* (Y) and *Reset all* (Select, with a Yes/No question) restore the defaults.

- **Difficulty** (saved with the game): Easy (enemy power x1/2, EXP x2, money x2), Normal (the original) or Hard
  (enemy power x2, money x1/2). The preset writes the same numbers as the Cheats screen, which stays the fine control
  (changing a cheat shows *Custom*); money here is the zeni the story's events give, since the original pays none for
  battles. Easy and Hard mark the save with the CHEATS badge.
  **Zeni from battles** (Off, On) has a won random battle also pay a few zeni, 1 to 3 by the number of enemies, with or
  without data packs (a story chapter whose battles already pay keeps its own amounts).
  **Quick win** (Off, On) wins a random battle at once when all its enemies together have less than half your party's BP:
  you go straight to the victory, with its EXP, items and zeni. Story battles, bosses and training are always fought,
  and so is a battle while the Scouter is on. Neither is a cheat: no badge.
- **Gameplay** (saved with the game): text speed (the original's five steps, Slowest to Fastest, the same setting as
  the Menu's Text entry), message auto-run after a short, normal or long wait, battle animation speed (x2 to x4: the
  attack animations run faster with the outcome unchanged; the music skips while they do), random encounters.
- **Video** (this PC): window or fullscreen, scale 2x to 8x, look (crisp, smooth or pixel: no filter), HD art on or off (off
  keeps the original sprites, from the next start), V-sync, 16:9 or the original 4:3, scanlines and a CRT filter. A change of display, scale or aspect asks *Keep* or *Revert* and reverts by itself
  after 10 seconds.
- **Audio** (this PC): one volume (the console mixes music and effects together) and stereo or mono.
- **Controls** (this PC): every SNES button and shortcut on the keyboard and on a gamepad; a key already in use is
  refused and the help says by which action.
- **Accessibility** (this PC): larger text, high-contrast menus (white windows, black text and frames) and a
  colour-blind-safe cursor (a bigger blue arrow with a bar under the row), with a sample window.
- **Game**: *Load game* goes on from the save of another slot without passing by the title, and *Restart game* closes the
  game and starts it again, for a change that waits for the next start such as a new HD pack. Both ask first: what you have
  not saved is lost. On Android the page also changes the mode and installs the HD pack, and Restart is in the touch MENU.

## Getting started

**Requirements.** Windows 10 or 11 (64-bit), a graphics card with Vulkan or DirectX 12, and your own ROM. For Android,
see [Android](#android) below.

### 1. Get your ROM

Dump the game from a cartridge you own. The game accepts one of these (a 512-byte copier header is removed
automatically):

| ROM | Size | CRC-32 | SHA-1 |
|---|---|---|---|
| **Klepto v1.02 English translation**, checksum fixed (the form the game keeps) | 1,048,576 bytes | `A8CF4F2A` | `6b612f6d99f2efc26f26fb22290bc732ada0ea6f` |
| Klepto v1.02 English translation, as released (header checksum not fixed) | 1,048,576 bytes | `3BB02A05` | - |
| **Japanese Rev 1** (the ROM the patch is made for), plus the patch below | - | `ADE7B968` | `6b5725765ddde078350ec61221ddb9bb252066a7` |

The English text is the fan translation **Klepto Software v1.02** (2016), a patch for the Japanese Rev 1 ROM. It
is distributed as an IPS patch, `dbz102.ips`, by ROM-hacking archives; it is not part of this project. Check your
files with any hashing tool (`certutil -hashfile "your.sfc" SHA1` on Windows, or the file's CRC-32 in your
patcher) against the table above.

A dump of the same game that is none of those images (another fan translation, a rebuild with the header checksum
left wrong) can still be played with `--force-rom`: the copier header is stripped and the game runs on it. A forced ROM
is not cached, so `--rom` has to be passed on every run: the launchers do not pass it, so play a dump like that from the
command line, or from a shortcut of your own. Everything built from the canonical image is then your own risk: the
catalogue of names and texts, the HD art and the recompiled code are made for `A8CF4F2A` and are not guaranteed to
line up. The Rust routines and the recompiled functions are hooked at that image's addresses whatever ROM is loaded,
which is harmless while a translation changed only text and is not when it changed code (a font routine of another
width, a text engine somewhere else), so a run that goes wrong on a forced ROM is not a bug report for the project. The
flag also lets the shared HD pack be installed on such a ROM instead of being refused.

### 2. Apply the patch (Japanese Rev 1 only)

If you already have the English version in one of the first two rows, skip this step. With the Japanese Rev 1 ROM
you can patch it yourself with any IPS patcher, or let the game do it: pass the patch with the ROM in step 4
(`--ips dbz102.ips`, or select both files and drag them onto `Set up my ROM.bat`). The game applies the patch,
requires the result to have the CRC-32 `3BB02A05`, fixes the header checksum and checks that the final image has
the CRC-32 `A8CF4F2A`, and refuses anything else.

### 3. Download

Download from the [Releases](../../releases) page. The game is in the newest release; the other files stay on the
release linked beside them:

- **`dbz-ssd-recompiled-windows.zip`**: the game. It holds `ssd-recompiled.exe`, `Play Classic.bat`,
  `Play Remastered.bat`, `Set up my ROM.bat`, a quickstart and the licences. It is built without the recompiled
  code (that is made from *your* ROM, [see below](#the-recompiled-build)).
- **[`hd-pack.zip`](../../releases/download/v0.7.9/hd-pack.zip)** (from v0.7.9; about 490 MB, optional, for the Remastered mode): the HD art, over 10,000
  pictures. Put it **next to
  `ssd-recompiled.exe` without unpacking it**.
- **`dbz-ssd-recompiled-android.apk`** (optional): the game for Android phones and tablets (64-bit ARM, Android 8 or
  later), see [Android](#android).
- **[`story-trunks.ssdpack`](../../releases/download/v0.7.0/story-trunks.ssdpack)** (from v0.7.0; optional, for
  Remastered): the [story chapters](#story-chapters) The Boy from the Future, The Androids and Perfect Cell.
- Four mods (optional, see [Mods](#mods)):
  [`free-progression.ssdpack`](../../releases/download/v0.7.9/free-progression.ssdpack) (v0.7.9),
  [`party-boosts.ssdpack`](../../releases/download/v0.3.16/party-boosts.ssdpack) (v0.3.16),
  [`ssj-kaioken.ssdpack`](../../releases/download/v0.3.9/ssj-kaioken.ssdpack) and
  [`ssj-goku-hd.ssdpack`](../../releases/download/v0.3.9/ssj-goku-hd.ssdpack) (v0.3.9).

### 4. First launch

1. Drag your ROM onto **`Set up my ROM.bat`** (once). The game identifies it, keeps a clean copy under
   `%LOCALAPPDATA%\dbz-ssd-recompiled\cache\rom\` and never needs the original file again. From a command line this
   is `ssd-recompiled.exe --rom "path\to\rom.sfc"`.
2. Start **`Play Classic.bat`** for the original game, or **`Play Remastered.bat`** for the HD version. The first
   Remastered start builds the HD data from your ROM and `hd-pack.zip` (under a minute, with progress messages in the
   console window); after that it starts at once. `--install-hd-pack <zip or folder>` installs a pack from anywhere.

**Keys.** Arrows = D-pad, X = A, Z = B, S = X, A = Y, Q = L, W = R, Enter = Start, Right Shift = Select. Tab cycles
the speed (x1, x2, x4, x8), P pauses, F5 and F9 save and load a state, 1 to 4 choose the state slot, F1 shows the
debug panel, F12 saves a screenshot as a PNG in your Pictures folder, Esc quits. A standard gamepad works too (the SNES layout by position).

**Where things are.** Saves, states and the cached ROM are under `%LOCALAPPDATA%\dbz-ssd-recompiled\`
(`SSD_DATA_DIR` overrides the folder). The last ten versions of your save are in `saves\backups\`
([how to put one back](#going-back-to-an-older-save)).

#### Going back to an older save

Each time you save, the game first copies the save that is there, with its bag, cheats and options, to a folder of its own in
`saves\backups\`, named with a number and the date and time of that save. It keeps the last ten. To put one back:

1. Close the game.
2. Move `ssd.sav`, `ssd.bag`, `ssd.cheats`, `ssd.mods` and `ssd.options` (those that are there) out of `saves\`, to a place of your
   own.
3. Copy all the files of the chosen folder into `saves\`. They belong together: take them all.
4. Start the game and choose Continue.

A story chapter has its own `backups\` in `saves\chapters\<chapter>\`: do the same there.

### Android

Install `dbz-ssd-recompiled-android.apk` (allow installs from your browser or file manager when the phone asks). Copy your
ROM and, for Remastered, `hd-pack.zip` to the phone (the Download folder is fine). The first launch asks for the ROM, the
mode and the HD pack with the system file picker, and installs the pack (a few minutes on a phone). The touch controls are
drawn over the game; a gamepad works too. The touch MENU has Save state and Load state with their slot, Cheats, Options,
Restart and Quit. With a gamepad, hold **Select + Start for two seconds** to open it in Remastered (the d-pad moves, A
chooses, B goes back; Restart is under *Game*); the touch controls hide while a gamepad is connected, and a tap on the
screen brings them back.

In Remastered, **Options > Video > Aspect** remembers a separate choice for each orientation. Turn the phone before
choosing the aspect and press **Keep**. For a taller picture above the buttons, try **4:3** in portrait with
**MENU > Options > Picture** set to **Large**. Choose **16:9** in landscape to see more of the map.

Performance on phones can still be improved a lot: see [Known bugs](#known-bugs).

### Mods

A mod (a *data pack*) changes the Remastered game and never Classic. Download its `.ssdpack` file, then in Remastered open
**Data packs** (**Y** on the title, or **Options > Gameplay > Data packs** on the map) and choose **Install a pack...**:
pick the file (on Android the system's file picker, on Windows the file dialog) and the game copies it into its `mods`
folder and switches it on. Press **X** (the `S` key on Windows) to apply; the game restarts at the title. On Windows you can also put the file in `%LOCALAPPDATA%\dbz-ssd-recompiled\mods\` yourself.
Besides the [story chapters](#story-chapters), there are four mods ([Download](#3-download) says where):

- **Super Saiyan Goku HD**: the Super Saiyan Goku's 27 battle poses redrawn with his hair standing up, past the box of
  the original sprite (which keeps it flat). The HD pack holds this art itself since 0.3.9: the mod is only for an older
  `hd-pack.zip`.
- **Super Saiyan Kaioken** (not canon): Goku can use the Kaioken while he is a Super Saiyan, up to x10; each move made in
  both costs 10% of his maximum HP. With his Super Saiyan poses redrawn with the Kaioken's aura, on the new Super Saiyan
  art.
- **Free progression** (**under test**): the story moves on events, never on levels or battle power, and every enemy
  is made for your weakest fighter (their BP read as a level): story and boss battles 3 levels above it, random battles at
  it. Options > Difficulty > Enemy levels changes the number (+1, +3, +5, +10; random battles are then 3 levels lower) or
  gives the game's own enemies back. The balance of the scaled bosses has not been
  played end to end yet: save often. It also raises the level cap to 999 (the party's EXP, BP, HP and KI go on past the
  game's table on the same curves, and the Super Saiyan Goku follows his level). It is for the main story: the story
  chapters have no level cap by themselves and keep their own level rules.
- **Party-wide boosts** (not canon): in a battle, the Guru object (BP +50 percent), Porunga's second wish (+1 level) and
  the Launch object (when it works: it makes the fighter's attacks favourites) work on the whole party instead of the one
  fighter chosen. The object is used up once, and each fighter gets what the game gives a single use (its level cap, its
  refusals).

Making your own: the format of a pack is in [`docs/mods/`](docs/mods/README.md), and
[Writing a story chapter](docs/mods/writing-a-chapter.md) walks through a chapter.

### Your own music

**The game ships no recorded music, and there is no music pack to download.** Without one it plays its own songs. To
hear your own tracks (on the title screen, in the story chapters, and in the original story for its battles, bosses,
victories, maps and interludes), build a pack from audio files you own with the **`music-kit`** folder of the Windows download
([`tools/music-kit`](tools/music-kit/) in the repository, with a script for Linux, macOS and Termux too):

1. Put your files in `music-kit/tracks`, each named after the theme it plays (`title.mp3`, `boss.ogg`, ...). Any number
   of themes: `music-kit/README.txt` lists them and says when each one plays.
2. Run `make-music-pack.bat` (elsewhere `bash make-music-pack.sh`). It writes `my-music.ssdpack`. Files that are not
   Ogg Vorbis are converted with [ffmpeg](https://ffmpeg.org/download.html), which you need to have.
3. In Remastered, on the title press **Y** (*Data packs*), choose **Install a pack...** and pick `my-music.ssdpack`
   (on Android, copy it to the phone's Download folder first).
4. Press **X** (the `S` key on Windows) to apply: the game restarts at the title.

The full reference of the format is [music.md](docs/mods/music.md). A pack of recordings you do not hold the rights to is
for your own use: do not share it.

### Translations

The game's text and the HD menus can be translated by players, without any change to the game. A translation is a
`<code>.tsv` file of the game's text, and optionally a `ui-<code>.tsv` of the HD menus' words, in the data folder
(`%LOCALAPPDATA%\dbz-ssd-recompiled\`) or beside the executable; a `#name` line gives the name the game shows and a `#font`
line the font to draw it with (put the font in `fonts\`). The first launch and **Options > Accessibility > Language** list
English and every translation found. No translation is included: the format and the tool that lists the game's text are in
[`docs/DEVELOPER.md`](docs/DEVELOPER.md) (`text-dump`), and [`docs/ui-rows.txt`](docs/ui-rows.txt) has the English rows of
the newer menus (training rooms, gravity machine, healing pod, shop, Load game and Restart game, Zeni from battles, Quick win and Always drop) to copy into a `ui-<code>.tsv`.

## Building from source

You need the Rust toolchain (`rustup` installs the version pinned in `rust-toolchain.toml`), CMake and a C compiler
(the MSVC build tools on Windows; SDL3 is built from source). No ROM is needed to build.

```powershell
git clone <this repository>
cd <this repository>

# Classic build: the game without the recompiled code, laid out like the prebuilt download in dist\dbz-ssd-recompiled-windows
tools\build-classic.ps1            # (Git Bash: tools/build-classic.sh)

# or just run it
cargo run --release -- --rom "path\to\rom.sfc"      # first launch; later launches need no --rom
```

### The recompiled build

```powershell
tools\build-recompiled.ps1 -Rom "path\to\rom.sfc"   # (Git Bash: tools/build-recompiled.sh --rom ...)
```

The script accepts your ROM (add `-Ips dbz102.ips` for the Japanese one), runs the recompiler on it
(`cargo run --release -p xtask -- recompile`, which writes `.work/recomp/`: the functions it finds from the
symbols file and the static call graph; traces made with `tools/re/` add more), and builds with
`--features recomp` (about ten minutes). The launchers of the resulting folder start the game with `--hooks rust`.
The generated code comes from your ROM: it stays on your machine and is not for sharing.

### The HD pack

A player installs `hd-pack.zip` as described above. To make the pack yourself you need the art store the art was
produced into (a folder per kind with an `index.json`):

```powershell
cargo run --release -p xtask -- hd-convert                       # the base pack of your ROM
cargo run --release -p xtask -- hd-import <art store> --masks <silhouettes>   # put the art in it (developer flow)
cargo run --release -p xtask -- hd-pack-public <art store> hd-pack.zip --masks <silhouettes>   # the shared download
```

`hd-pack-public` writes the art as WebP (lossless for the sprites, pictures and cards; high-quality lossy for the
large map tiles), the indexes that find it, and nothing the ROM holds, then installs the result into a scratch
folder and compares it with the developer flow.

### Developer commands

`cargo run --release -p xtask -- <command>`; [`docs/DEVELOPER.md`](docs/DEVELOPER.md) documents each one:
`make-replays`, `verify-replays`, `standalone-diff`, `coverage`, `bench`, `hd-parity`, `hd-wide`, `hd-art`,
`hd-tour`, `menu-test`, `recompile`, `framecheck`, `fuzz-recomp`, `disasm`, `routines`, `probe`, `shots`, `catalogue`,
`save-dump`, `save-edit`, `export-public`, `publish-check`.

## How it works

| Crate | What it does |
|---|---|
| `third_party/jgenesis/*` | The vendored SNES core (CPU, sound processors, video), with a documented patch list |
| `ssd-rom` | Identifies and normalises the ROM (CRC-32 and SHA-1, copier header, IPS patch, header checksum) |
| `ssd-oracle` | A safe wrapper of the core: run frames, snapshot and restore, read and write memory, hooks, lockstep timing |
| `ssd-game` | The Rust game logic: hand-ported routines, the Classic and Enhanced rulesets, the cheats |
| `ssd-recomp`, `ssd-recomp-gen` | The 65816 to Rust recompiler, and the place its output is built in |
| `ssd-catalogue`, `ssd-save` | The typed game data read from your ROM, and the battery save format |
| `ssd-hd`, `ssd-hdpack` | The HD renderer (frame-end re-rendering, art binding, widescreen) and the HD pack builder and installer |
| `ssd-menus` | The Enhanced menus, bag and cheats screens |
| `ssd-mod` | The data packs: the pack format, its checks and builder, the mods and the story chapters |
| `ssd-app`, `ssd-android` | The `ssd-recompiled` program (window, input, audio, debug panel) and its Android shell |
| `xtask` | The developer commands: replays, verification, research tools, pack and export tools |

**Lockstep verification.** A *replay* is the recording of every frame's controller input from power-on. Two
machines play it: the original, and one with the Rust routines. At each synchronisation point (the game's main-loop
wait for the vertical blank) they must have the same work RAM, registers and timing; a difference stops the run and
saves a state that reproduces it.

**The recompiler** decodes 65816 code from the ROM, finds function entries and register widths from traces, the
symbols file and the jump tables, and emits Rust that goes through the core's bus; a block is cut where a timing
event could come, so that the original runs only the few instructions around one. Everything it cannot prove it
leaves to the original.

**Nothing of the game is stored.** The repository, the releases and the HD pack contain no ROM data: the game reads
tables, graphics and text from your ROM at run time, and the HD art is found by hashes of that data.
`cargo xtask publish-check` refuses any file that holds a run of ROM bytes.

## Testing

```powershell
cargo fmt -p ssd-rom -p ssd-oracle -p ssd-game -p ssd-app -p ssd-catalogue -p ssd-save -p ssd-hd -p ssd-hdpack -p xtask -p ssd-recomp -p ssd-menus -p ssd-mod -- --check
cargo clippy -p ssd-rom -p ssd-oracle -p ssd-game -p ssd-app -p ssd-catalogue -p ssd-save -p ssd-hd -p ssd-hdpack -p xtask -p ssd-recomp -p ssd-menus -p ssd-mod --all-targets -- -D warnings
cargo test  -p ssd-rom -p ssd-oracle -p ssd-game -p ssd-app -p ssd-catalogue -p ssd-save -p ssd-hd -p ssd-hdpack -p xtask -p ssd-recomp -p ssd-menus -p ssd-mod
cargo xtask publish-check
```

Tests that need your ROM are `#[ignore]`d and read `SSD_ROM_PATH`. The verification of the game itself needs the
ROM and the replays, which you make from your ROM with `cargo run --release -p xtask -- make-replays` (the scripts
that drive them are in the repository). See [`CONTRIBUTING.md`](CONTRIBUTING.md).

## Known bugs

These are the things we know are not right yet.

<!-- KNOWN-BUGS:BEGIN -->
**Remastered (HD)**

- A few **effects in battle** (about 0.3 % of their pixels) and some figures that the original draws merged together for a
  frame are still drawn from the original's pixels, made bigger.

**Both modes**

- **Fast-forward**: x8 needs 480 emulated frames a second and holds it on the development machine when nothing else loads it (about 570); on a slower or busy machine it can top out lower (x4 needs 240 and holds).
- **Japanese Rev 1 plus `--ips`** is implemented and unit-tested, but has not been tried end to end with a real
  Japanese ROM.
- **Android performance** can be improved a lot. The game runs the original machine cycle by cycle on one core, and the
  phone's system decides how fast that core may run: x1 is steady on a recent phone, x4 reaches about 220 frames a second,
  and long sessions warm the phone and use more battery than they should.
- **Free progression** (mod) is under test: the scaled bosses can be much harder or easier than in the original. Past
  level 99 the battle HUD and the level-up message still show at most 99 and a 24-bit BP ([#23](../../issues/23)).
- **Windows and Android only.** Linux and macOS have not been tried.
<!-- KNOWN-BUGS:END -->

Found another one? Please [open an issue](#help-wanted-try-it-and-tell-us) with the version, the ROM's CRC-32, what you
did and, if you can, a screenshot.

## Roadmap

The project has a verified Classic game, a working recompiler, a complete Remastered mode, mods and three story chapters.
The plan from here is new content. Dates are not promised; each milestone ships when it is verified.

### Done

| | Milestone | What it delivered |
|---|---|---|
| **M0** | **Boot** | The original game runs in a native window (SDL3, wgpu) with audio, keyboard and gamepad. The ROM is identified by CRC-32 and SHA-1, normalised (copier header, IPS patch, header checksum) and cached. |
| **M1** | **Verification machinery** | A vendored SNES core with documented patches; hooks at original code addresses; per-call checking of every Rust routine; recorded *replays* and whole-session lockstep verification; a debug panel (routines, memory, debugger, replays); the symbols file that names the game's code and data. |
| **M2** | **Porting and catalogue** | The first 59 routines ported to Rust and checked against the original; research notes on the game's data; a typed catalogue of characters, enemies, encounters, attacks and objects; the battery save format and a save editor; 20 scripted replays of the story's secrets and both endings. |
| **M3** | **The recompiler** | A static 65816 to Rust recompiler that runs on your ROM; cycle-exact through the core's bus, with hand-over to the original where it cannot follow; verified on 28 replays, frame by frame, and by a differential fuzzer. |
| **M4** | **Enhanced menus and bag** | The field command window, Menu list, Zeni window and Item screen redrawn in the original's style; a 60-slot bag with stacks of 99; story items pinned; Enhanced mode as a named set of differences that never touch Classic. |
| **M5** | **Cheats** | The Cheats screen (damage, defence, EXP, Z cards, zeni, endless items, random battles, enemy count and power) with per-slot persistence and the scripted-fight safety. |
| **M6** | **HD graphics and widescreen** | The frame-end HD renderer (pixel-exact against the PPU), 16:9, HD text, soft shadows, card tooltips, and the HD art: portraits and faces, fighters and effects, field sprites, maps, battle backgrounds, title and story pictures, cards, Mode 7 flights. |
| **M7** | **Options and difficulty** | The Options screen in the original's style: difficulty presets over the cheats' numbers, gameplay (text speed, message auto-run, battle animation speed, random encounters), video (fullscreen, scale, look, 16:9 or 4:3, scanlines, CRT, V-sync, Keep or Revert), audio (volume, mono or stereo), keyboard and gamepad remapping, accessibility (larger text, high contrast, a colour-blind-safe cursor); saved with the game or kept for the PC. |
| **M8** | **HD polish** | HD art for the last field sprites and the town rooms, story scenes checked by an audit of every replay (flicker, faces, margins, missing art), palette-exact recolouring of every layer, a fast-forward that keeps x8, and the scripted fights checked with cheats. |
| **M9** | **Android** | The Remastered game on phones and tablets: touch controls in the original's style (a layout you can move, a large or full-screen picture, Restart and Quit), gamepads, your own ROM and the HD pack picked on the device and installed on the first launch, a steady speed and sound on adaptive-refresh screens, a pixel-art launcher icon and a signed release build. |
| **M10** | **Mods and data packs** | The item spawner and the zeni multiplier; data packs that add or replace maps, text, enemies, items and art without touching the ROM, a scene language, Tiled maps, one-file packaging with checks, the Data packs screen on the title; four mods (Super Saiyan Goku HD, Super Saiyan Kaioken, Free progression, Party-wide boosts) and the documentation to make more. |

### M11: The Androids and Cell arc (in progress)

New story chapters after the Frieza saga, faithful to the anime, English only.

- Done: [The Boy from the Future](#the-boy-from-the-future) (0.4.0), [The Androids](#the-androids) (0.5.0) and
  [Perfect Cell](#perfect-cell) (0.7.0), with the engine they needed: towns, interiors, shops, people, capsules, story
  pictures, chapter music, the gravity room, a fusion, Super Saiyan turns, battle power past 24 bits, levels with no cap,
  enemies that change form, form cards, ladders of trials, a party of the moment and scenes inside a battle.
- Next: **The Cell Games**: the ten days before the tournament, the Dragon Balls, the arena and the final against the
  perfect Cell.

### M12: The Majin Buu arc

- The Buu saga: the World Tournament, **inside Buu**, the Fusion Dance, and the final battles.
- **Fusions** as playable characters, with their own cards and attacks.
- More new maps, shops, civilians and regeneration rooms.

### M13: Platforms and controls

- **Controller profiles** (the remapping came with M7).
- **Linux and macOS** builds, and the **Steam Deck** (controller layout, handheld resolution).
- Packaged releases for each platform.

### Ideas, maybe

- Online-free **speedrun tools**: input recording shown in game, a splits overlay.
- **Photo mode** at HD scale, with the UI hidden.
- A **bestiary and card collection** screen.
- An **accuracy mode** that always plays the recompiled code, for comparison with the original.
- A lighter **HD renderer on phones**, for a steadier frame rate at the higher speeds.

## FAQ

**Is this a ROM hack or an emulator?** Neither exactly. It contains an emulator core, and a rewrite of the game's
logic that is checked against the original machine code, and (in Remastered) a renderer that redraws what the core
drew. Everything the game needs comes from your ROM.

**Can I play without the HD pack?** Yes. Classic needs nothing, and Remastered without `hd-pack.zip` draws the game's
own pictures larger, with the HD text, 16:9, new menus and cheats.

**Why do I need to give it my ROM?** Because the game is not ours to share. The game keeps a normalised copy in your
user folder and builds everything else from it.

**Do my saves work in both modes?** Yes. The battery save is the cartridge's own format, shared by Classic and
Remastered. The bag, the cheats and the options saved with the game are kept in small files beside them (`ssd.bag`, `ssd.cheats`, `ssd.options`; the
settings of this PC are in `ssd.settings`), and a save that Classic plays afterwards rebuilds
the bag from the game's list.

**Will there be a Linux, macOS or Steam Deck version?** The dependencies (SDL3, wgpu) are portable but only Windows
and Android are built and tested; Linux, macOS and the Steam Deck are [on the roadmap](#roadmap) (M13).

**Why GPL-3.0?** The emulator core it is built on is GPL-3.0, so the whole program is.

**Where do I report a bug or a takedown request?** In this repository's issues. For a bug, attach the game's log:
Options > Gameplay > Share log (Android) or Open log folder (Windows); after a crash the next start offers it too.

## Credits

- **jgenesis**, by jsgroth and contributors: the SNES emulator core, vendored under the GPL-3.0.
- **Klepto Software**: the English translation (v1.02) that the English game is made from.
- **The original game:** *Dragon Ball Z: Super Saiya Densetsu*, published by Bandai in 1992, from the manga by Akira
  Toriyama and the anime by Toei Animation.
- **Fonts** (SIL Open Font License 1.1; the licence texts are in `assets/fonts/`):
  - **Share Tech Mono** (Carrois Type Design): the HD text of the game and the Remastered menus.
  - **DotGothic16** (The DotGothic16 Project Authors): the Japanese kanji that the Remastered menus show.
  - **IBM Plex Sans** (IBM Corp.) and **JetBrains Mono** (The JetBrains Mono Project Authors): the debug panel.
  - **Kaisei Decol** (The Kaisei Decol Project Authors): the kanji and numerals of the HD battle cards in the art pack
    (the font itself is not distributed).
- The authors of **snesrecomp** and the other SNES static recompilation projects, which showed the approach works;
  **Mesen2** and **Ghidra**, used for the research behind the notes in `docs/re/`.
- The Dragon Ball and SNES preservation communities, whose notes on the game's secrets and data helped.

See [`NOTICE.md`](NOTICE.md) for third-party licences.

## Contributors

- **DvDxDvD**: Android fixes, translation support (with the Traditional Chinese font and the game's messages and names in
  the player's language), change of language from the touch menu and optional release signing.
- **pietrondo**: `--force-rom`, which plays a dump that is none of the known images.

## License

- **Code**: the **GNU General Public License v3.0** ([`LICENSE`](LICENSE)). The vendored jgenesis crates keep their
  own licence file, and the fonts keep the SIL Open Font License.
- **HD art pack** (`hd-pack.zip`) and the **drawings of the data packs** (`.ssdpack`), separate downloads:
  **CC BY-NC-SA 4.0**, attribution to this project, no commercial use ([`LICENSE-ART.md`](LICENSE-ART.md)).
- The game's own code, graphics, sound and text belong to their owners and are not part of this project.
- **Windows and Android only.** Linux and macOS have not been tried.
<!-- KNOWN-BUGS:END -->

Found another one? Please [open an issue](#help-wanted-try-it-and-tell-us) with the version, the ROM's CRC-32, what you
did and, if you can, a screenshot.

## Roadmap

The project has a verified Classic game, a working recompiler, a complete Remastered mode, mods and two story chapters.
The plan from here is new content. Dates are not promised; each milestone ships when it is verified.

### Done

| | Milestone | What it delivered |
|---|---|---|
| **M0** | **Boot** | The original game runs in a native window (SDL3, wgpu) with audio, keyboard and gamepad. The ROM is identified by CRC-32 and SHA-1, normalised (copier header, IPS patch, header checksum) and cached. |
| **M1** | **Verification machinery** | A vendored SNES core with documented patches; hooks at original code addresses; per-call checking of every Rust routine; recorded *replays* and whole-session lockstep verification; a debug panel (routines, memory, debugger, replays); the symbols file that names the game's code and data. |
| **M2** | **Porting and catalogue** | The first 59 routines ported to Rust and checked against the original; research notes on the game's data; a typed catalogue of characters, enemies, encounters, attacks and objects; the battery save format and a save editor; 20 scripted replays of the story's secrets and both endings. |
| **M3** | **The recompiler** | A static 65816 to Rust recompiler that runs on your ROM; cycle-exact through the core's bus, with hand-over to the original where it cannot follow; verified on 28 replays, frame by frame, and by a differential fuzzer. |
| **M4** | **Enhanced menus and bag** | The field command window, Menu list, Zeni window and Item screen redrawn in the original's style; a 60-slot bag with stacks of 99; story items pinned; Enhanced mode as a named set of differences that never touch Classic. |
| **M5** | **Cheats** | The Cheats screen (damage, defence, EXP, Z cards, zeni, endless items, random battles, enemy count and power) with per-slot persistence and the scripted-fight safety. |
| **M6** | **HD graphics and widescreen** | The frame-end HD renderer (pixel-exact against the PPU), 16:9, HD text, soft shadows, card tooltips, and the HD art: portraits and faces, fighters and effects, field sprites, maps, battle backgrounds, title and story pictures, cards, Mode 7 flights. |
| **M7** | **Options and difficulty** | The Options screen in the original's style: difficulty presets over the cheats' numbers, gameplay (text speed, message auto-run, battle animation speed, random encounters), video (fullscreen, scale, look, 16:9 or 4:3, scanlines, CRT, V-sync, Keep or Revert), audio (volume, mono or stereo), keyboard and gamepad remapping, accessibility (larger text, high contrast, a colour-blind-safe cursor); saved with the game or kept for the PC. |
| **M8** | **HD polish** | HD art for the last field sprites and the town rooms, story scenes checked by an audit of every replay (flicker, faces, margins, missing art), palette-exact recolouring of every layer, a fast-forward that keeps x8, and the scripted fights checked with cheats. |
| **M9** | **Android** | The Remastered game on phones and tablets: touch controls in the original's style (a layout you can move, a large or full-screen picture, Restart and Quit), gamepads, your own ROM and the HD pack picked on the device and installed on the first launch, a steady speed and sound on adaptive-refresh screens, a pixel-art launcher icon and a signed release build. |
| **M10** | **Mods and data packs** | The item spawner and the zeni multiplier; data packs that add or replace maps, text, enemies, items and art without touching the ROM, a scene language, Tiled maps, one-file packaging with checks, the Data packs screen on the title; four mods (Super Saiyan Goku HD, Super Saiyan Kaioken, Free progression, Party-wide boosts) and the documentation to make more. |

### M11: The Androids and Cell arc (in progress)

New story chapters after the Frieza saga, faithful to the anime, English only.

- Done: [The Boy from the Future](#the-boy-from-the-future) (0.4.0), [The Androids](#the-androids) (0.5.0) and
  [Perfect Cell](#perfect-cell) (0.7.0), with the engine they needed: towns, interiors, shops, people, capsules, story
  pictures, chapter music, the gravity room, a fusion, Super Saiyan turns, battle power past 24 bits, levels with no cap,
  enemies that change form, form cards, ladders of trials, a party of the moment and scenes inside a battle.
- Next: **The Cell Games**: the ten days before the tournament, the Dragon Balls, the arena and the final against the
  perfect Cell.

### M12: The Majin Buu arc

- The Buu saga: the World Tournament, **inside Buu**, the Fusion Dance, and the final battles.
- **Fusions** as playable characters, with their own cards and attacks.
- More new maps, shops, civilians and regeneration rooms.

### M13: Platforms and controls

- **Controller profiles** (the remapping came with M7).
- **Linux and macOS** builds, and the **Steam Deck** (controller layout, handheld resolution).
- Packaged releases for each platform.

### Ideas, maybe

- Online-free **speedrun tools**: input recording shown in game, a splits overlay.
- **Photo mode** at HD scale, with the UI hidden.
- A **bestiary and card collection** screen.
- An **accuracy mode** that always plays the recompiled code, for comparison with the original.
- A lighter **HD renderer on phones**, for a steadier frame rate at the higher speeds.

## FAQ

**Is this a ROM hack or an emulator?** Neither exactly. It contains an emulator core, and a rewrite of the game's
logic that is checked against the original machine code, and (in Remastered) a renderer that redraws what the core
drew. Everything the game needs comes from your ROM.

**Can I play without the HD pack?** Yes. Classic needs nothing, and Remastered without `hd-pack.zip` draws the game's
own pictures larger, with the HD text, 16:9, new menus and cheats.

**Why do I need to give it my ROM?** Because the game is not ours to share. The game keeps a normalised copy in your
user folder and builds everything else from it.

**Do my saves work in both modes?** Yes. The battery save is the cartridge's own format, shared by Classic and
Remastered. The bag, the cheats and the options saved with the game are kept in small files beside them (`ssd.bag`, `ssd.cheats`, `ssd.options`; the
settings of this PC are in `ssd.settings`), and a save that Classic plays afterwards rebuilds
the bag from the game's list.

**Can I go back to an older save?** Yes: the game keeps the last ten versions. See
[Going back to an older save](#going-back-to-an-older-save).

**Will there be a Linux, macOS or Steam Deck version?** The dependencies (SDL3, wgpu) are portable but only Windows
and Android are built and tested; Linux, macOS and the Steam Deck are [on the roadmap](#roadmap) (M13).

**Why GPL-3.0?** The emulator core it is built on is GPL-3.0, so the whole program is.

**Where do I report a bug or a takedown request?** In this repository's issues. For a bug, attach the game's log:
Options > Gameplay > Share log (Android) or Open log folder (Windows); after a crash the next start offers it too.

## Credits

- **jgenesis**, by jsgroth and contributors: the SNES emulator core, vendored under the GPL-3.0.
- **Klepto Software**: the English translation (v1.02) that the English game is made from.
- **The original game:** *Dragon Ball Z: Super Saiya Densetsu*, published by Bandai in 1992, from the manga by Akira
  Toriyama and the anime by Toei Animation.
- **Fonts** (SIL Open Font License 1.1; the licence texts are in `assets/fonts/`):
  - **Share Tech Mono** (Carrois Type Design): the HD text of the game and the Remastered menus.
  - **DotGothic16** (The DotGothic16 Project Authors): the Japanese kanji that the Remastered menus show.
  - **IBM Plex Sans** (IBM Corp.) and **JetBrains Mono** (The JetBrains Mono Project Authors): the debug panel.
  - **Kaisei Decol** (The Kaisei Decol Project Authors): the kanji and numerals of the HD battle cards in the art pack
    (the font itself is not distributed).
- The authors of **snesrecomp** and the other SNES static recompilation projects, which showed the approach works;
  **Mesen2** and **Ghidra**, used for the research behind the notes in `docs/re/`.
- The Dragon Ball and SNES preservation communities, whose notes on the game's secrets and data helped.

See [`NOTICE.md`](NOTICE.md) for third-party licences.

## License

- **Code**: the **GNU General Public License v3.0** ([`LICENSE`](LICENSE)). The vendored jgenesis crates keep their
  own licence file, and the fonts keep the SIL Open Font License.
- **HD art pack** (`hd-pack.zip`, a separate download): **CC BY-NC-SA 4.0**, attribution to this project, no
  commercial use ([`LICENSE-ART.md`](LICENSE-ART.md)).
- The game's own code, graphics, sound and text belong to their owners and are not part of this project.
