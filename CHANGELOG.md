# Changelog

## 0.7.19 (2027-01-01)

An easier first start on Windows, and a fix for the order of a party of nine. There is no new HD pack: keep the one of 0.7.14.

### First start on Windows

- The game asks for your ROM on screen, as on Android and Linux: "Play Classic.bat" and "Play Remastered.bat" no longer send
  you to another file first. Dragging the ROM onto "Set up my ROM.bat" still works.
- `ssd-recompiled.exe` started by itself, as RecompLauncher and other launchers do, asks for the ROM, the mode and the HD pack
  once, then starts in that mode, where it closed with a message before (#157). "Set up my ROM.bat" opens the choice again.

### Fixes

- "Apply order" works with a party of nine too, as at the end of "The Boy from the Future": Goku, the ninth, can lead. The
  menu closed and the order stayed as it was.

## 0.7.18 (2027-01-01)

One fix, for the sound of the Remastered menus. There is no new HD pack: keep the one of 0.7.14.

### Fixes

- The music no longer stutters when a menu of the Remastered opens, closes or runs a choice (Menu, Items, Look, Fly), nor
  speeds up for a moment on the way back from Cards. It goes on at its own speed and jumps once, with a short fade, to
  where the game is (#156).

## 0.7.17 (2027-01-01)

One fix, for Android. There is no new HD pack: keep the one of 0.7.14.

### Fixes

- On phones that refuse the performance session the game asks Android for, like the POCO F5 of the report, the game no
  longer closes as it starts, in Classic and in the Remastered (#158).

## 0.7.16 (2026-12-30)

A way to put right the saves of the transformation bug fixed in 0.7.15, and fixes by Filip Michalski: thank you. His changes
carry the number of their pull request. There is no new HD pack: keep the one of 0.7.14.

### New

- **Battle power left over from a transformation**: a save of the story chapters made before 0.7.15 may hold a fighter who
  kept the power of a form after a knockout. When such a save is loaded, the Remastered shows the power now and as it
  should be, and offers to restore it. Nothing changes unless you choose "Restore", and your save only when you save.

### Fixes

- In Options > Controls > Keyboard, the gamepad's B or a tap on the B on the screen now leaves "Press a key...": without a
  keyboard there was no way back (#149).
- In 16:9, buildings and other map objects keep their HD drawing as they cross the edges of the picture, down to the last
  pixels (#154).
- A house or another map object that scrolls off the bottom of the map keeps the same drawing: colours no longer change on
  the way out, like the chimney on the first island (#155).

### Linux

- The Linux guide explains the gamepad profiles on a Steam Deck and what to do if the Flatpak closes after the mode is
  chosen under Gamescope (#151).

### For developers

- `hd-skip-check` follows the last three frames of a batch, as the game does (#150); the replay captures and checks keep the
  16:9 map wide while it fades (#152); the HD coverage of the margins is compared before rounding (#153).

## 0.7.15 (2026-12-30)

Gamepad profiles, a smoother picture and many fixes, most of them by Filip Michalski: thank you. His changes carry the
number of their pull request. **Recordings (replays) made with an earlier version no longer play; saves and save states
do.** There is no new HD pack: keep the one of 0.7.14.

### New

- **Gamepad profiles**: in Options > Controls > Gamepad, the box beside Screenshot switches between SNES, Xbox / Deck and
  PlayStation, and each keeps its own buttons. SNES is the default and keeps the buttons you had. Reset page keeps the
  profile you use and puts its buttons back; the other two stay as they are (#137).

### Smoother, and lighter on power

- In the Remastered, with the 4:3 picture, scanlines or the CRT filter on, a still or paused picture is no longer redone
  every frame, which saves power (#138).
- With scanlines or the CRT filter on, the picture stutters less, for example in flight (#147).
- The first-launch and language screens no longer redraw while nothing changes (#144).

### Fixes

- In 16:9, characters who turn or move during a story scene no longer do so a moment early at the edges of the screen
  (#140).
- When a character teleports on the map, as in the duel with Ginyu, pieces of a battle sprite no longer flash over the
  characters (#148).
- In the Remastered, a stray black pixel no longer flashes on a character, as in the battle with Cui (#143).
- In the Remastered, a save state now holds the right picture itself, not that of an earlier scene (#134).
- At display scales such as 175%, the picture no longer drops to a smaller size or loses its last row or column (#145).
- Sound no longer starts, cuts out and starts again just after you load a state (#146).
- With two gamepads connected, releasing a button on one no longer releases it for the other, and unplugging one no longer
  releases what you hold on the keyboard or the touch screen (#136).
- Builds of the Android app no longer pair the library of one SDL version with the Java code of another, which made the app
  refuse to start (#139).
- A fighter knocked out while transformed is himself again. In the story chapters, when Goku, Vegeta or Trunks fell as a
  Super Saiyan or in a stronger form, he could keep the battle power of the form for good (two to six times his own), and
  one who fell while the others fought on stayed in the form too. Now he has his own form and battle power back, however
  the battle ends. A save made after it happened keeps what it has.

### For pack makers

- `absorb_bp_percent`, by lming888 (pull request #132): thank you. A unit with `absorbs_ki` can also gain battle power with
  each ki attack it absorbs, a percent of what it has, for that battle only ([docs/mods/tables.md](docs/mods/tables.md)).
- Where a lost story battle or a ladder's trial brings the fallen back, they have the battle power they had before the
  fight: a Kaioken or a power-up object no longer stays with them.

## 0.7.14 (2026-12-30)

Ready-made packages for Linux, with a first-time setup on screen, by Filip Michalski (pull request #128): thank you.
There is also a new `hd-pack.zip` and several fixes. Your saves and the data packs stay as they are. **The Linux packages
are new and have had little use on real desktops:**
Filip ran both on Debian and Bazzite, we have not tried them on a desktop, and nobody has tried them on a Steam Deck.

### Linux packages

- Two downloads for 64-bit PCs (x86-64) with the same game in them: an AppImage
  (`dbz-ssd-recompiled-linux-x86_64.AppImage`, glibc 2.30 or newer) and a Flatpak
  (`dbz-ssd-recompiled-linux-x86_64.flatpak`, Flatpak 1.15.6 or newer). Both need a graphics card with Vulkan. Your ROM
  and `hd-pack.zip` are not in them.
- The first start asks on screen for your ROM (and the patch of a Japanese one), for Classic or Remastered and for
  `hd-pack.zip`, much as on Android. You pick the files in your system's file window, and the game remembers the choice.
  Start it with `--setup mode` or `--setup pack` to change it.
- What each one can see: the AppImage is an ordinary program and can read what your account can. The Flatpak asks for
  the display, sound and controllers, not for your files or the network: it gets only the files you pick.
- If the file window cannot be opened, the game says so. On a handheld, do the first start in Desktop Mode.
- Installing, updating, adding to Steam and the controls are in [the Linux guide](tools/linux/README.md).

### Linux: where your saves are

- The AppImage uses the same folder as a build from source, `~/.local/share/dbz-ssd-recompiled` (or
  `$XDG_DATA_HOME/dbz-ssd-recompiled`). The Flatpak has its own,
  `~/.var/app/io.github.jackrushante.DBZSSDRecompiled/data/dbz-ssd-recompiled`. Neither moves anything by itself.
- To go from one to the other: close the game, copy both folders somewhere safe, put the destination folder aside if
  there is one, and copy the whole folder you played with to its place.

### Changes

- Linux: starting a story chapter, applying data packs and restarting now go on in the same process, so a launcher such
  as Steam keeps following the game.
- Android: the setup's button to go on without the HD pack now reads "Skip installation", with a note that without a
  pack the game starts in Classic.
- Android and Windows: when the system's file window cannot be opened, the game now says so instead of doing nothing.

### Fixes

- With the HD pack in 16:9, pictures of the story that move over the edge of the last map no longer have that map's art
  behind them: the two ship take-offs, the space pods and the Ginyu Force's pose.
- In the Remastered, loading a state while the game is paused (MENU on the touch screen, or P) no longer leaves the
  picture of an earlier scene behind until you resume: the game runs one frame to draw the state you loaded.
- On the first-start screens (the language, and the setup on Android and Linux) the left stick moves the choice, as the
  d-pad does (by Filip Michalski, pull request #142): thank you.
- In the Remastered, the shadows of two fighters standing close together are no longer drawn as bright streaks.
- In the Remastered, a character cut off by the edge of the screen is no longer drawn with the picture of something
  else.

### HD pack

- New `hd-pack.zip`. It is still optional and the one of 0.7.9 keeps working. On Windows put it next to the game, in
  place of the old one, without unpacking it; on Android pick it in Options > Game; on Linux start the game with
  `--setup pack`.
- Saibaman and Mr. Popo have their HD art on the field too.
- The sky is back in the scene where Shenron is summoned: it was black.
- Gohan stays the same Gohan through the whole take-off, with his white aura (#66). Thanks to LoudSwordfish for the
  video.
- The space pods have one design whether they touch or not, and the Capsule Corp. ship has one design through its
  take-off, with no frames left in the original art.
- The Namek ship of the departure and arrival scenes is in HD.
- Frieza no longer gets Nail's head on the field, nor another character's head when he flies.

## 0.7.13 (2026-12-29)

Mostly speed, and one folder for your files on Linux, by Filip Michalski (pull requests #101, #103 to #118, #121,
#127, #130, #131 and #133): thank you. The packs and your saves stay as they are. **On Linux the game now looks for your
files in another place: read the next section.**

### Linux: where your files are

- Saves, save states, settings, data packs, the HD art and the ROM cache are now in one folder, wherever you start the
  game from: `~/.local/share/dbz-ssd-recompiled`, or `$XDG_DATA_HOME/dbz-ssd-recompiled` if you have set that variable
  (#127). Before, they were in a `dbz-ssd-recompiled` folder inside the folder you started the game from.
- Nothing is moved. To keep your files, copy what is in the old folder into the new one, or start the game with
  `SSD_DATA_DIR` set to the full path of the old folder.
- If the new folder has no saves yet, and there is an old folder with saves where you start the game or beside the
  program, the game says so at start, on a page titled "Saves from an earlier version". It shows where the old saves
  are, where this version keeps its files and how to use them. Continue starts without them.

### Faster

- In our measurement, drawing a frame of the Remastered takes less than half the processor time on average that it took
  in 0.7.12: part of it is cheaper drawing, part is not drawing again what has not changed. That was one recorded
  stretch of play at 2x on a desktop, not a promise for every scene or device.
- Filip Michalski's figures from real devices, for the average drawing time of a recorded battle at 2x: from 11.55 to
  6.71 ms on an AYN Thor and from 66.96 to 24.15 ms on a Pixel 6.
- The field menu keeps full speed on handhelds such as the AYN Thor, where it fell to about 47 frames a second (#101).
- Fewer hitches: the first attack of a battle, the first lines of text, the first view of a map, the large figures of
  the opening and of the flights, and the command window after a long combo (#103, #105, #107, #108, #112).
- With Smooth latency, the default, a picture that has not changed is no longer drawn again (#106), and an unchanged
  screen is not sent to the display again (#111).
- On Android the 16:9 picture is split into smaller jobs, so the faster cores take more of them (#117).
- Flights and many smaller steps of the drawing cost less (#104, #109, #110, #113 to #116, #118 and #121).

### Fixes

- The shadow under a figure in the air no longer turns into a flat grey oval when the picture is drawn on a single
  thread.
- In 16:9, people in the side margins now change pose together with those in the middle (#130).
- After a pause the sound no longer drops out for an instant when the game goes on (#131).
- Touch controls with Auto battle: after a state load, the buttons of the battle or of the map are the right ones from
  the first picture (#133).
- Linux: taking a screenshot no longer closes the game where the system has no Pictures folder. The picture goes to
  the `screenshots` folder beside your saves.

### For translators

- `docs/ui-rows.txt` has the five rows of the Linux page about earlier saves.

## 0.7.12 (2026-12-29)

A large round of fixes by Filip Michalski (pull requests #90 to #100, #102, #119, #120, #122 to #125 and #129): thank
you. The packs and your saves stay as they are.

### New

- **16:9 Fill**, a third choice in Options > Video > Aspect. It stretches the scenes that have black sides, such as
  battles and rooms, to the full width; the characters get wider. Regular 16:9 stays the default (#90).
- **On Android, portrait and landscape each remember their own Aspect**, for example 4:3 upright and 16:9 on the side
  (#96).

### Fixes

- The 16:9 picture no longer narrows and jumps sideways just before a battle or a building (#90).
- The Classic windows no longer come back while taking off and landing on the first island, or for Talk and Look after
  Status and after leaving a building (#102).
- Back on the Cards screen no longer shows broken cards for a moment (#119).
- Loading a state shows the restored map from the first picture (#99), and a state saved with a menu open gets the map
  back behind it, also when you load it from a battle (#100).
- The field menu keeps the highlighted choice after loading a state, and after Android closed the game (#92).
- The battle Cheats stay available while you choose the cards (#94).
- In the story chapters, flying over a town building no longer takes you inside (#98).
- On the title screen the shortcuts no longer cover the credits or the scrolling story, and in 4:3 the original labels no
  longer show under the menu (#95, #120).
- The first window fits smaller displays (#122).
- Classic recordings played in Remastered highlight the right menu entries (#123).

### Fixes (Android)

- **The game starts on devices with 16 KB memory pages** (#91).
- If Android stops the game while it is loading, your place is no longer lost and the packs stay on (#93), also when you
  press Home in the first moments of a start (#129).
- The small touch layout stays on through the whole battle, so Start and Select no longer cover the cards (#94).
- Changing a touch setting while the game asks "Apply video changes?" no longer saves a choice you have not kept (#97).
- With Show FPS on, the counter no longer covers the title shortcuts when they move to the top of the screen (#95).

### For translators

- `docs/ui-rows.txt` has the row "16:9 Fill" and the new help of Aspect.

### Documentation

- The README has one roadmap, one FAQ and one credits section again, and the guides for Android and for chapter authors
  are up to date (#125). The HD snapshot test counts each failed picture once (#124).

## 0.7.11 (2026-12-27)

Three more fixes for Android, about what happens when the screen goes off, again the work of Filip Michalski (pull
requests #87 to #89): thank you. On Windows only the version changes. The packs and your saves stay as they are.

### Fixes (Android)

- **Turning the screen off saves where you are at once.** Until now the game wrote it only when the screen came back
  on, so if Android closed the game in the meantime your place was lost. The game also lets go of the sound while it is
  away (#88).
- **Turning the screen off while the game is starting no longer closes it** (#89).
- **The Video options no longer offer Window or Fullscreen**, which a phone has no use for: undoing a video change could
  bring the system bars over the touch buttons. The settings kept on the phone are labelled "This device" on every
  page (#87).

### For translators

- `docs/ui-rows.txt` has the row "This device".

## 0.7.10 (2026-12-27)

Six fixes for Android, most of them for the touch controls and for what happens when Android stops the game. All six
are the work of Filip Michalski, who wrote them and tried them on an AYN Thor (pull requests #81 to #86): thank you.
On Windows only the version changes. The packs and your saves stay as they are.

### Fixes (Android)

- **Hiding the touch controls gives the whole screen to the game.** With a gamepad connected and the phone upright, the
  dark band of the controls stayed over most of the picture, and with Hide controls the picture stayed small. The three
  dots now bring the controls back with a gamepad connected too (#81).
- **The Remastered menus stay clear of the touch buttons.** On a 16:9 screen the D-pad covered Talk and Look and the
  face buttons covered the choices in Options. Now every menu fits between the controls, as the Data packs screen did.
  On those screens the text is smaller while the controls show; on a wider phone little changes (#82).
- **A very quick tap on a touch button is no longer lost** (#83).
- **A menu left open when Android closes the game in the background comes back with the map behind it**, not with a
  black screen (#84).
- **Pressing a button while a gamepad is still connecting no longer quits the game** (#85).
- **Leaving the game right after it starts no longer turns the data packs off at the next launch**, which also lost the
  place where you had stopped (#86).

## 0.7.9 (2026-12-27)

A cheat that players asked for, a new rule for the enemies of Free Progression, and seven fixes for the Remastered, with
a new `hd-pack.zip` and a new `free-progression.ssdpack`. Your saves stay as they are.

### New

- **Cheat "Cards on map"** (Cheats > Cards, off by default): with it on, the Kaio and Guru cards can be used from the
  Items screen outside battle. The fighter you choose keeps the BP (25 percent more with Kaio, 50 with Guru) and you
  keep the card, as an old glitch of the cartridge allowed. As there, a fighter who took a card takes the next one after
  a battle has ended. With the Party Boosts pack, Guru raises the whole party (#76).
- **Free Progression 0.6.0: the enemies are made for your weakest fighter.** Until now they followed the mean level of
  your three strongest fighters, so the weaker ones fell behind and the strong ones never stood out. Now they follow the
  BP of the weakest: two fighters of the same level can be far apart in BP, and it is the BP that counts. Story and boss
  battles are made 3 levels above him, random battles 3 levels lower than those, and Options > Difficulty > Enemy levels
  lets you choose +1, +3, +5 or +10, or Original for the game's own enemies. The pack needs the game 0.7.9; the story
  chapters keep their own rule (#52).

### Fixes

- **Long lines of dialogue stay inside their box.** In the Remastered some lines ran off and ended at the far left of
  the screen, as the original game shows them; Classic is unchanged (#74).
- **A Launch card that fails shows its name and the game's own message**, not scrambled text (#77).
- **In battle the card's name box no longer covers the list of attacks**, nor the list of enemies (#75).
- **The training rooms show their fighters the first time too**, when you enter one after a shop (#78).
- **The gravity machine no longer shows the old window** after the story has moved to a new chapter (#74).
- **Characters standing close to each other keep their look.** With the HD pack Bulma, at the healing house, changed
  drawing as you walked up to her, and at times fell back to the old sprite (#79).
- **The Saibamen at Mr. Popo's house are no longer drawn as yellow rabbits.** Until they have a right HD drawing they
  show the original sprites, all four alike (#80).

### For translators

- `docs/ui-rows.txt` has the rows of the new cheat and of the Enemy levels choices.

## 0.7.8 (2026-12-27)

Two fixes for the Remastered with the HD pack, and a new `hd-pack.zip`. Your saves and the data packs stay as they are.

### Fixes

- **The characters that fly towards the screen are whole.** With the HD pack Raditz, in the opening scene, was cut at the
  chin, the hands and the tips of the shoulder guards; the other flights had the same fault (#72).
- **The thin strip that flickered at the top of the picture in those scenes is gone**, with or without the HD pack. The
  original game shows it too, and Classic still does (#72).
- **Krillin no longer turns blond every other moment at Kame House** (#73).

### HD pack

- New `hd-pack.zip` with the corrected pictures; it replaces the one of 0.7.5. On Windows put it next to the game without
  unpacking it; on Android pick it in Options > Game. Use it with 0.7.8.

## 0.7.7 (2026-12-26)

Five additions that players asked for, all in the Remastered, and three fixes. Your saves, the data packs and the HD pack
of 0.7.5 stay as they are.

### New

- **The shop sells and buys several units at once.** A counter asks how many: Left/Right changes it by 1, Up/Down by 10
  (#58).
- **Load game and Restart game** in Options > Game, now on the PC too: load another save, or restart the game, without
  leaving it. On Android the Game page gets Load game (#53).
- **Quick win** (Options > Difficulty, off by default): a random battle against enemies with less than half your party's
  BP is won at once, with its EXP, items and Zeni. Story battles are always fought (#57).
- **Zeni from battles** (Options > Difficulty, off by default): a won random battle also pays 1 to 3 Zeni, more with more
  enemies (#52).
- **Always drop** (Cheats > Battle): the enemies you beat always leave the items they can leave (#49).

### Fixes

- **The message about who leaves the party on Namek names the right people.** When Nail left, it said "Chiaotzu and Emi
  leave the group", as the original game does (#71).
- **In 4:3, the original game's windows no longer show above and below the Remastered shop and the Continue list.**
- **A save state made before the first Save keeps the slot's difficulty and money choice.**

### For translators

- `docs/ui-rows.txt` lists the English rows of the newer menus, ready to copy into a `ui-<code>.tsv`.

## 0.7.6 (2026-12-26)

More fixes for the Remastered menus from your reports. Your saves, the data packs and the HD pack of 0.7.5 stay as they
are.

### Fixes

- **The training rooms, the gravity machine and the healing pod have their own Remastered screens.** They showed the
  original game's windows (#47, #61, #51).
- **The training room tells what a fight costs and how many trainings are left**, and shows the trainer's answer when you
  cannot pay.
- **Taking off, landing, and Talk or Look with nobody in front of you no longer show the original menu**, not even for a
  moment, in 16:9 and in 4:3 (#46).

## 0.7.5 (2026-12-26)

A release of fixes for the Remastered mode, again from your reports, and a new HD pack with corrected pictures. Your saves
and the data packs stay as they are.

### Fixes

- **The HD pack installs again.** Since 0.7.2 a first install of `hd-pack.zip` stopped with "... is not a file inside the
  pack". A pack installed before that kept working (#70).
- **The pause menu on the map shows the whole party.** Only the first two members had their portrait and their HP and KI
  bars (#45).
- **The guests of Namek have their own portrait and name.** Nail, Tsumuri, Maima, Dende and Emi (Cargo) had a black picture
  and a "?" in the Remastered menus, and Emi was called Tsumuri in battle (#54).
- **Shops on Namek are kept by a Namekian**, not by Baba (#64).
- **The training rooms show their choices, their cursor and the fighters again.** They were drawn as one of Baba's shops,
  without a cursor (#47).
- **Card descriptions are complete.** The "Z" and the dash of Yemma's, Baba's and Goku's cards were missing, for example in
  "Change a card's attack to Z" (#63).
- **Enemy names in battle messages no longer start with three apostrophes.** Classic shows them as the original does (#48).
- **Bulma's welcome in her house on Namek stays inside the message box** (#62).
- **In fast flight a random battle is no longer followed at once by another.** The original queues one or two more battles
  half of the time; Classic still does (#56).
- **Random battles on the first maps no longer stop** when Goku reaches level 5 or Piccolo level 4, as they do in the
  original until the next chapter (#55).
- **In caves and houses, holes, capsules and other objects in the side areas of the 16:9 view are drawn whole** (#67).
- **Piccolo no longer flips between two drawings** on the field and when a battle fades in (#66).

### New

- **The Options screen shows the game's version** (#35).

### HD pack

A new `hd-pack.zip` comes with this release and needs this version of the game. On Windows put it next to the game: it is
installed at the next start of the Remastered. On Android pick it with the HD pack button in Options > Game.

- **Grandpa Gohan's card** no longer has a second pair of eyes on the forehead (#65).
- **King Kai looks like King Kai** in his training battle and on his card (#68).
- **Vegeta's portrait is whole when he lands on Earth**, and Nappa looks like himself in that scene. Yamcha's portrait shows
  his scars and no blood (#69).
- Dende, Nappa, Ginyu and Frieza showed another drawing in some scenes; they now show their own.

## 0.7.4 (2026-12-25)

A release of fixes for the Remastered mode, all from your reports, and two new options. Your saves, the packs and the HD
pack of 0.3.17 stay as they are.

### Fixes

- **Fullscreen fills the screen from the start.** On a 2560 x 1440 monitor, for example, the game started as a small
  picture in the middle until the scale was changed: `Play Remastered.bat` asked for a fixed scale at every start. The
  picture now fills the screen at any scale, and the scale you choose in Options > Video is the one used (#34).
- **Fast flight has the flying menu.** It showed the walking commands, and "Look" opened the original's item screen. Now it
  has Land, Item and Menu, as normal flight does (#38).
- **The Cards screen shows your cards without the HD pack.** Without the pack, or with "HD art" off, every card had the same
  placeholder picture (#39).
- **The enemy's status window in battle** (X on the battle menu) is no longer covered by the party's panel (#36).
- **The map stays in 16:9 after the Status screen.** It went back to 4:3 until the next battle (#40).
- **Cave entrances, people and animals stay visible in the wide sides of the map.** They vanished as soon as they left the
  original's 4:3 area (#42).
- **Long battle lines stay in their box.** Some of Raditz's and Goku's lines ran over the border and stayed on screen
  under the next messages. They now wrap inside the box. Classic shows them as the original does (#43).
- **Going back from the Cards screen is quicker, and no longer freezes the game in flight.** Back closes the original's menu
  and opens it again behind the picture, and it took its time: a stutter on the ground, and in the air a random battle could
  start in between and stop the game for several seconds. Now it takes about a quarter of the time, and a battle that
  starts just then simply begins (#41).

### New options

- **Card numbers** (Options > Accessibility): "1 2 3" shows the defence value of the cards as a western digit instead of the
  Japanese numeral, in battle and in the menus. Off by default (#37).
- **Enemy levels** (Options > Difficulty, with a pack that changes them, such as Free Progression): "Original" gives the
  enemies the game's own levels, HP, BP and EXP, from the next battle on. "Follow the party" stays the default (#44).

## 0.7.3 (2026-12-24)

One fix. Your saves, the packs and the HD pack of 0.3.17 stay as they are.

- **Card tooltips without the HD pack.** In the Remastered mode the card under the cursor now says what its kanji means
  ("Kami / God") even when the HD pack is not installed or "HD art" is off. Before, the tooltip needed the pack (#33).

## 0.7.2 (2026-12-22)

A release of fixes, from a full audit of the code: your saves first, then the data packs, the menus' picture and the
story chapters. The Story Chapters pack, `story-trunks.ssdpack`, is now 0.12.1: install it again from the Data packs
screen, your chapter saves stay. The HD pack of 0.3.17 and the other packs work with this version.

### Saves

Saves of earlier versions open as before.

- **Remastered: loading a save state no longer takes your saves back.** A state holds the saves of its moment, and loading
  an old one put them back over everything you had saved since, in all three slots. Now your saves stay as they are: the
  state only goes back to that moment of the game. If you then save, the slot you choose gets that game, with its own bag,
  cheats and options. Classic is unchanged: there a state is the whole console, saves included.
- **Automatic copies of your save.** Before a save is written over, the game copies the one that is there, with its bag,
  cheats and options, to `saves\backups\`, and keeps the last ten. The story chapters have their own. The README says how to
  put one back by hand.
- **A save that cannot be written no longer closes the game.** With a full disk, for example, a notice says so, and the
  game tries again every few seconds until the save is written. A save state that cannot be written is told too.
- Remastered: two save slots with the same items and the same zeni are no longer taken for one another. The game could
  give the bag, the cheats or the story's progress of one to the other, or lose an item just used or found.
- Remastered: saving to another slot than the one you loaded keeps the whole bag there too. It was rebuilt from the
  original's item list when you continued from that slot.
- A power cut or a crash in the middle of a save leaves the old save or the new one, whole, each with its bag, cheats and
  options. "Start again" in a story chapter no longer removes the old save before the new one is written.
- The game's log says when the bag, the cheats or the options of a save are missing, instead of making them again in
  silence.

### Story chapters

- The save at the end of a chapter keeps each fighter's own power level when one of them is down. They were swapped.
- A fusion counts levels above 99: at level 150 the fused fighter had less than a third of his power.
- A charged move is no longer lost when an enemy changes form in the same battle.
- The EXP of a battle stops at its highest value instead of starting again from zero.
- "The Androids": leaving Kame House after Goku's recovery no longer drops you in the farm village; after the ending
  the island's jetty and the old town's east road ask where to go, so the villages and Karin's Tower can be
  reached again.
- "Perfect Cell": a fighter who fell in the Cell fights comes back healthy instead of vanishing at the next one; Gohan
  no longer appears twice at the end of the first part; a character can no longer join twice or make a tenth member
  (which froze the scene).
- Story pack texts: the year in the Room of Spirit and Time now counts as one year, a few lines that contradicted the
  story are rewritten, Piccolo has his fused face in the lab, and some English errors are fixed.

### Data packs

- Data packs: a downloaded pack can no longer write outside the game's folders, and a damaged or hostile one (a
  picture or a zip far too large) is refused instead of stopping the game at every start.
- Data packs: installing an update now takes effect even when the old file had another name; of two files of one pack
  the later version counts and the list shows one line.
- Data packs: an install that fails leaves the pack you had. A pack made for a newer game says to update the game.
- If the last start did not reach the title screen, the next one runs without data packs and says so, so a bad pack
  can be uninstalled from the Data packs screen. The start after that uses your packs again.
- Data packs screen: with many packs the list scrolls instead of running over "Apply" and out of the window.
- Music packs: a damaged track file is left out instead of closing the game.
- HD pack: an art index that names a file outside its own folder is refused.
- Closing the game while the HD pack is installing no longer blocks the next install for an hour.
- The loading screen shows the steps of the HD pack's install, and says so if the HD art could not be installed.

### Picture, controls, sound and Android

- Remastered: with the 4:3 picture (Options > Video > Aspect) the menus no longer squeeze the map behind them, and the
  map keeps the scanlines and the CRT filter while a menu is open.
- Touch controls: the Data packs screen no longer shrinks the picture; only its windows keep clear of the controls.
- The game no longer closes when the graphics driver restarts or is updated while it runs.
- A gamepad's left stick moves like the d-pad, in eight directions.
- With no audio device at start-up (headphones plugged in later, a monitor switched on late), the sound starts as soon
  as one appears.
- Android and low-memory PCs: the large HD backgrounds of the flying scenes are no longer all kept in memory, and the
  HD art read so far is let go when the system runs short.
- Android: changing the system language or font size no longer restarts the game, and leaving the game ends it for
  good, so the next start is a clean one.
- A damaged options file that is not even text is set aside and the defaults apply; it used to stop the game from
  starting.
- The game no longer warns that the last session did not end well when you only closed it during the first setup.

### Translations

- A translation file can key a story chapter's message by the chapter and the message's id,
  `msg:<chapter>:<id>` (`/p2`, `/p3`... for the next pages), so each chapter shows its own text where a plain key is a
  different line in each one (#27). The plain keys, and the files without `msg:` rows, work as before. Thanks to
  lming888 for the idea and the code (#30).
- A translation whose font is missing is listed with the name of the font it needs, and one that names a
  font the game already has uses it.
- The menus' font follows the language chosen in the Options without a restart, and a menu label the
  screen had cut short is translated too.

### For modders and contributors

- On a fresh clone the tests that need the story pack's drawings are skipped with a note
  instead of failing.
- The checks that run before publishing now refuse archives and key files, read ROM bytes written as a memory dump or
  in assembler notation in every text file, scan the README's pictures, and catch passwords written without quotes.
- The Windows folder and the Android app carry the licence texts of everything they are built with; the README says
  which release each download is on, and credits the contributors.
- The programs no longer carry the folders of the computer that built them.

## 0.7.1 (2026-12-14)

Two small changes in Remastered. The packs stay as they are: the Story Chapters pack 0.12.0 of 0.7.0 and the
HD pack of 0.3.17 work with this version.

- Remastered: losing Gohan's practice fight with Piccolo in the cave is no longer taken for a Game Over (#28). The
  story goes on there, as in the original, but at the next battle the bag was rebuilt from the original's item list (one
  card of each kind) and the cheats went back to off. Now the bag and the cheats stay as they were. Thanks to lming888
  for the report and the trace.
- Music packs: the `battle`, `boss`, `victory`, `field` and `story` tracks now also replace the original game's songs in
  the main story, not only in the story chapters (#29): the battle song, the last fight's, the victory song, the songs
  of the maps and the story's interludes. A song or a theme with no track keeps the game's own music, and without such
  a track nothing changes. Thanks to dbz401 for the idea.

## 0.7.0 (2026-12-11)

The third story chapter, "Perfect Cell". The Story Chapters pack, `story-trunks.ssdpack`, is now 0.12.0 and needs this
version of the game: install it over the one you have.

### The third story chapter: Perfect Cell

- **Four days after the Androids woke, something else is hunting.** Whole towns are found empty, with the clothes left
  on the ground. The story starts in Gingertown, where Piccolo goes ahead alone and meets Cell; it goes down to a third
  floor under Doctor Gero's lab, out to a canyon in the storm where Vegeta trains alone, and to the airfield town that
  Cell is emptying; then Kame House, the Lookout and the Room of Spirit and Time; the islands, where Android 17 and
  Android 16 make their stand; and the rocky coast, where Cell becomes perfect and announces his tournament. It is a fan
  story made as a data pack, played in Remastered; Classic is never changed. It is open to everyone: you need neither a
  finished game nor the earlier chapters.
- **New places** with their own ground, buildings and interiors: Gingertown, with houses to look into and a shop with
  nobody in it; Gero's basement; the canyon; the airfield town, with its runway, terminal and shop; the Room and the
  white void around it; the islands and the coast. The Lookout is larger, and the places of "The Androids" that the
  story crosses are there again.
- **Cell in his three forms.** He changes form in the middle of a battle, his tail takes HP and KI, his Solar Flare
  costs the party a turn, and the story plays scenes inside the fights. Some fights can be lost and the story goes on.
  Losing an ordinary battle is still a Game Over: save often.
- **The Room is played.** Vegeta and Trunks go in as a pair: a ladder of trials against phantoms of old enemies, and the
  last one against each other. A lost trial is tried again, a won one gives levels at once, and the air is thin: every
  round costs a little KI. They come out with new cards: **Super Vegeta**, and the **Ultra** form of Trunks, which hits
  very hard, acts last and seldom lands.
- **The party of the moment.** The story hands you the fighters of each fight: Piccolo alone, the pair in the Room,
  **Android 16** against Cell, Tien alone, Vegeta alone. The whole party is back afterwards.
- **New moves:** Vegeta's Final Flash (a turn of charge, then the blow) and Big Bang Attack, Tien's Kikoho (each shot is
  paid in HP), Piccolo's Hellzone, Android 16's Hell's Flash.
- **New enemies:** the creatures that escaped from Gero's tanks, in the basement and in random battles in the canyon, and
  a failed prototype that guards the last tank.
- **Drawn story pictures** at the key moments, with the dialogue over them, and new battle art: Cell's forms, Android 16,
  Super Vegeta, Ultra Trunks.
- **After the end** the party stays on the field and can walk the chapter's maps again. Save to keep the finished story.

### How to play it

- **What you need:** this version of the game, Remastered, `hd-pack.zip` installed, and the new **`story-trunks.ssdpack`**
  (story pack 0.12.0, all three chapters; do not unzip it).
- **Install and start it:** on the title press **Y** (*Data packs*), **A** on **Install a pack...** and pick the file (it
  replaces the pack you have). Under **Chapters**, move to **Perfect Cell** and press **A**.
- **Levels.** Nobody starts below level 72. **New start**: the party at level 72. **From a saved game**: the levels of one
  of your main saves, or of the save of another chapter, raised to 72 where they are lower; the saves are only read.
- **Coming back:** title, **Y**, **A** on the chapter, **A** on **Continue**. The chapter has its own saves
  (`saves\chapters\cell\`); your main-story saves are never touched.

### All three chapters

- **No level cap, for anyone, and no mod is needed.** From level 48 on every fighter levels on one EXP curve: the same
  EXP is the same level. Gohan, Krillin, Tien, Yamcha and Chiaotzu have two and a half times the battle power they had
  at the same level. A chapter's save made with an earlier pack goes on as it is: its battle power is the save's, and
  the levels gained from then on bring the new numbers. A fighter saved with more EXP than its level needs gets those
  levels after its next fight.
- **Free progression** (mod, 0.5.0) is for the main story. While a chapter is played its level rules are the chapter's
  own.
- **The Super Saiyan doubles the battle power** (it was 150 percent). The Ultra card of Trunks is 300 percent of the
  Super Saiyan's: six times his own.
- **Trunks has a base form**, with battle art of his own; the Super Saiyan is his card. Fights that the story starts
  with him transformed give him the form.
- **Goku has no Kaioken command** in the chapters. The main story keeps it.
- **The figure that walks on the map is the party's first fighter**, and follows a change of the party's order at once.
  Trunks, Vegeta, Krillin, Yamcha, Tien and Android 16 have walking figures of their own, and every figure takes off,
  flies and lands as itself, with its shadow.

### Fixes

- A form card's turn (the Super Saiyan card and the new ones) no longer hangs when a member of the party is down. 0.6.9
  had this in "The Androids".
- Super Saiyan Vegeta's KI moves show one figure, whole and facing the enemy: two drawings overlapped.
- Android 18's battle poses are redrawn in her own style, and Android 16's battle drawings show his whole figure; for a
  few frames he could look like another fighter.
- A fighter that borrows another's set of poses is drawn from its own art in every piece, facing either way, and never
  from a much bigger pose.
- No outline of the original sprite around a fighter in the light of a form card's turn.
- The camera stays inside the map when a map is loaded near its edge.
- Doctor Gero's lab: doors, stairs and walls are easier to read.
- With a raised level cap, a battle gives no EXP for an empty enemy slot.

### For pack makers

- Scenes, maps, triggers, themes and a pack's entries can be limited to chapters; a chapter's party can be put aside for
  "the party of the moment", with guests, and given back.
- Tables: a form is a row (its card, its numbers, what it costs, its line), an enemy changes form in a battle, attacks
  drain, stun, cost HP, take two turns or act first, units regenerate, a pack's own units go past 128, and a ladder of
  trials is a table.
- Scenes: an interlude plays a pack's scene inside a story battle; a shop has its own lines, or nobody in it.
- Art: walking figures per fighter with their flight poses, and a margin around a variant for a figure broader than the
  frame it borrows. `mod-pose-check` and `mod-pose-cuts` look for borrowed frames with no drawing of the unit.
- The formats are in `docs/mods/`.

## 0.6.9 (2026-12-08)

Smoother Remastered on slower phones, and fixes.

- Android, Remastered: on a phone that cannot draw the 4x picture at full speed (it keeps showing fewer than 57 frames a
  second while you play), the game lowers the Scale to 2x by itself, once. The new Scale is saved, a notice on screen
  says so, and Options > Video changes it back. A phone that keeps up stays at 4x, and a Scale you choose is never
  changed. Thanks to Filip Michalski for the report and the measurements (pull request #25).
- Remastered: the map you walk on draws faster at 4x and above (about 15% faster at 4x and 30% at 8x), with exactly the
  same picture.
- "The Androids": Super Saiyan Vegeta's hair and boots are no longer cut in battle. Eight of his poses are redrawn at his
  full size, closer to the game's own pose, and his three attack close-ups are redrawn with clean hands.
- Shops, Remastered: the line for an object that cannot be sold now names it ("The X can't be sold."); 0.6.8 still showed
  the original's Dragon Radar line there.

## 0.6.8 (2026-12-07)

Fixes for 0.6.7.

- "The Boy from the Future": the cave on the wasteland can be entered from anywhere in the dark opening of the rock, not
  only from a strip a few pixels wide on its left. The cave in the mountains of "The Androids" has the same wider mouth.
- "The Androids": the cave in the mountains and the way out of the woods say so, when the story keeps them shut, instead
  of staying silent.
- Shops in the chapters: the Sell list no longer answers "You'll need this to find the Dragonballs" for every object the
  shop does not list. A shop pays its own price for what it lists and the game's usual price for the rest of the bag; only
  an object with no price or a key of the story (the real Dragon Radar) is refused, and the HD shop names it.

## 0.6.7 (2026-12-05)

Fixes for 0.6.6.

- Packs with battle powers past 16,777,215: the save editor shows and edits the whole battle power of a fighter who is
  not in the party, and saving keeps it.
- The same packs: the enemies set aside while the party is split come back with their whole battle power, also after a
  save and a load.

## 0.6.6 (2026-12-05)

Fixes for 0.6.5.

- Packs with battle powers past 16,777,215: when the story rebuilt or reshuffled the party (a new chapter, a fighter
  joining, leaving or coming back, the split parties, a gravity trial), the extra part of a battle power stayed with the
  party position, so a fighter could show and use another's battle power. It now follows the fighter, out of the party
  too.
- The same packs: saving while a member was knocked out could give those below them the wrong battle power on loading.
  Saves already made this way keep what they hold.
- A chapter started from the saved game takes the whole battle power of a fighter who is not in the party.

## 0.6.5 (2026-12-05)

Fixes for 0.6.4.

- Remastered: the party's panel along the top of a battle lists every fighter, up to five, not only the first three.
  With five the window is a little taller than the original's.
- Packs with battle powers past 16,777,215: an enemy could start a battle with the extra part of an earlier battle's
  enemy, and show an absurd battle power, when the enemy scaling does not act on that battle (a scripted loss, or a
  fight after a gravity trial in a pack without the scaling). The enemies of every new battle now start clean.

## 0.6.4 (2026-12-05)

The rest of the battle menu in HD.

- Remastered: the party's panel along the top of a battle (names, HP, KI, BP) and Pick's list of fighters (portrait,
  class, level, HP, KI, BP) are HD windows, with full names, live values and large numbers inside the window. As in the
  original, the panel lists the first three members and Pick pages through all of them three at a time.
- Music packs: the game ships no recorded music. The new `music-kit` folder (in the Windows download, and
  `music-pack-kit.zip` on the release) builds a music pack from audio files you own; the README says how.

## 0.6.3 (2026-12-05)

HD battle menu.

- Remastered: the battle's command window (Atk., Item, Run, Menu), Pick and Auto, the enemy list of an attack, Run's
  message and the Menu list are HD windows over the battle; the controls and the results are the original's.
- The battle's Menu has Options and Cheats under Stats, Order and Text. During a battle the Options refuse what would
  restart the game.

## 0.6.2 (2026-12-05)

Fixes for 0.6.1. The Story Chapters pack, `story-trunks.ssdpack`, is now 0.11.1: install it over the one of 0.6.0.

- "The Androids": Vegeta starts the fight with Android 19 as the Super Saiyan he arrived as, with the form's battle
  power; after it he is himself again and has the Super Saiyan card in his list of moves.
- Music: with a music pack on, opening the party's Status page from the field menu no longer cuts to the original's
  song; the track that plays goes on.
- Remastered: the Scouter says how it works. It is put on from the map (Item > Use: it leaves the bag and reads an enemy
  as the next battles open); in a battle the Item list now says to use it on the map, and other objects of the wrong
  place say where they work.
- Remastered: Continue keeps its HD screens while the original draws and fades its own windows, and "Load this game?"
  is in HD again after another look at a slot.
- Remastered: the original's menu windows no longer flash between HD screens: opening the battle's Item list, Stats,
  Order and Text over a battle, and Talk (the shop), Look and Fly from the command window.

## 0.6.1 (2026-12-05)

Fixes for 0.6.0.

- Battle: a large BP in the party list at the top no longer drops onto the line below and over the window's frame; it
  stays on its member's line, shortened when needed (164.5M, 1.8B).

## 0.6.0 (2026-12-05)

Levels past 99 with whole numbers, Smart Auto, HD screens in place of the original's menus, data packs installed once
with a loading screen (issue #24) and an always-on log. The Story Chapters pack, `story-trunks.ssdpack`, is now 0.11.0:
install it over the one of 0.5.1.

### Start-up

- Black screen at start with large data packs (Android): the start now shows what it is doing, no longer checks and reads
  the packs twice, and remembers an accepted check, so later starts are much shorter.
- A pack is installed once (also one copied into `mods`), with a percent; switching packs off and on installs nothing,
  and the files of removed or updated packs are cleaned up. Large packs open and build about ten times faster.
- An unpack cut short is done again. A pack that cannot be loaded is left out by name and the others load. A start that
  fails says why in a message.

- Data packs: **Select** uninstalls the pack under the cursor, after a Yes/No question (on Android too). Chapter saves
  are kept.

### Log and bug reports

- The game always writes a log (`logs` in the data folder, the last five sessions), crashes with their backtrace
  included. Options > Gameplay > Share log (Android) or Open log folder (Windows).
- After a crash, or a start that never reached the title screen, the next start says so and offers the log.

### HD screens

- Shops, Porunga's wishes, the title menu, Continue and "Load game?" have HD screens; the Dragon Radar has an HD frame.
- The HD menus write money as "N Zeni" everywhere (before: "040P", "Pt").

### Menus

- Remastered: using an item, on the map and in battle, has its own HD screen (the party with its figures, the card to
  change, "Can't use" and the other lines) instead of the original's windows.
- The Scouter reads a chapter's enemy whole, however large its battle power, instead of breaking or stopping at
  16,777,215; Remastered writes the number as every screen does (19,000,000; 1.8B).

### Music

- Two new themes for music packs and chapters: `menace` (the villains' scenes) and `hype` (a turn for the better).
- New theme `title`: a music pack can give the title screen its own track.
- A battle no longer carries the map's track: with no track for its theme, the game's own battle music plays.
- Story Chapters 0.11.0: the music of both chapters' scenes chosen anew; the crater has the walking theme.

### Chapters

- A fighter who joins or comes back arrives at least 3 levels under the party's highest, with that level's numbers.
- "From a saved game" also brings the save's money and items (not the story's own).

### Levels, numbers and battle

- New option, Options > Gameplay > Smart Auto (on until switched off): in battle, Auto plays a technique card as the
  strongest technique the fighter's KI pays, instead of the next one of the fighter's rotation.
- Past level 99 and with large numbers, no more letters in place of digits: levels up to 999 and HP and KI up to 65,535
  (before: cut at 9,999) are shown whole in the menus and in battle.
- BP is written with thousands separators, and past 999,999,999 as `1.8B`, `12.4T`.
- Healing, form changes, power-ups and the battle's BP comparisons no longer wrap around with very large values.
- Guru's and King Kai's BP boosts and Porunga's level wish are computed on the whole BP: no more wrong BP, or a boost
  that stopped at 9,999,999, with large values.
- Using an item in battle with large HP and KI: the list behind the member panel shows them whole, on two lines a
  fighter, and the panel shows a shorter number without the tail of the one before.
- The original's Status screens fit large HP, KI and BP, and no stray level number appears on a member's page.
- Auto no longer lets a weaker fighter choose first once BP passes about 8 million.
- In a battle, Menu > Stats, Order and Text now open the same screens as the field menu, not the original's.
- Story chapters: the two-handed strike, the dive and a few other battle poses are no longer drawn with the original's
  low-resolution sprites; each shows the nearest HD pose of the same fighter.
- A pack's enemies keep their pictures after the battle's Menu: they no longer turn into the original soldiers they
  borrow their shape from.

## 0.5.1 (2026-12-04)

Fixes. The Story Chapters pack, `story-trunks.ssdpack`, is now 0.9.1: install it over the one of 0.5.0.

### Combat

- The Super Saiyan card now shows the transformation (aura, flashes, hair turning gold) and no longer attacks.
- Goku and Vegeta are back to normal after a Super Saiyan's battle.
- Remastered: Goku's Kamehameha is blue, as in the anime.
- Remastered: chapter enemies coming in, thrown up or falling at the edge of the screen no longer flash another fighter's picture.

### Music

- Chapters: a battle keeps its music during the attacks that take over the screen (it jumped to another song and started again).
- Chapters: the map's music goes on inside houses, shops and the clinic.
- The Androids: Vegeta's arrival has its music, not a song of the main game.
- Music packs: a track's loop no longer plays the few milliseconds of padding after the end of its file.
- Music packs: for a moment no pack has a track for, the track that is playing goes on, with no song of the original in between.

### Maps

- The Androids: doors open at the door that is drawn, no longer from the ground in front of it or beside it.

## 0.5.0 (2026-12-04)

### The second story chapter: The Androids

- **Three years after Trunks' warning, May 12.** The Androids arrive. The story starts on an island city, goes out to the
  wasteland, up into the mountains and into Doctor Gero's lab, then through the countryside, the old town, ruined villages,
  Kame House and Karin's Tower, up to Kami's Lookout, and ends at an empty time machine. Vegeta and Trunks join on the way.
  It is a fan story made as a data pack, played in Remastered; Classic is never changed. It is open to everyone: you need
  neither a finished game nor the first chapter.
- **New places** with their own ground, buildings and interiors: streets and parks, mountain passes, caves and laboratory
  floors, farms and villages, houses you can walk into, a clinic that heals the party, and the Lookout.
- **Fights.** Random battles of one to five enemies, story fights against the Androids (some of them can be lost and the story
  goes on), Super Saiyan turns for Goku and Vegeta that cost KI on every move, a fusion, and Androids that absorb ki.
  Gero's lab goes two floors deeper, where an **optional boss**, the Proto Android, waits. Losing an ordinary battle is
  still a Game Over: save often.
- **Shops** to buy and sell at, **capsules** and other finds lying in the open, and a **gravity room** in the city's ship:
  trials from 10 to 1000 times gravity for extra EXP.
- **Stills:** drawn full-screen pictures with the dialogue over them at the key moments.
- **After the end** the party stays on the field and can walk every map of the chapter again, with new ways between them.
  Save to keep the finished story.
- **A full bag loses no gift:** the game says you can't carry any more, and the gift waits where it was, with Karin, or,
  when the story has moved on, with the gardener of the farm road.
- **Master Roshi, Karin and Yajirobe look like themselves** on the field.

### How to play it

- **What you need:** this version of the game, Remastered, `hd-pack.zip` installed, and the new **`story-trunks.ssdpack`**
  (story pack 0.9.0, both chapters; do not unzip it).
- **Install and start it:** on the title press **Y** (*Data packs*), **A** on **Install a pack...** and pick the file (if you
  have the pack of 0.4.0, this replaces it). Under **Chapters**, move to **The Androids** and press **A**.
- **Levels.** Nobody starts below level 60. **New start**: the party at level 60. **From a saved game**: the levels of one of
  your main saves, or of your **The Boy from the Future** chapter save, raised to 60 where they are lower; the saves are
  only read. The chapter lets levels go past 48 by itself: no other mod is needed.
- **Coming back:** title, **Y**, **A** on the chapter, **A** on **Continue**. The chapter has its own saves
  (`saves\chapters\androids\`); your main-story saves are never touched.
- If you played an earlier test build of this chapter, a saved game of the shorter chapter goes on from where it is.

### The Boy from the Future, since 0.4.0

- The wasteland map is **new**: drawn on its own ground, with plateaus, paths, craters and a rope bridge. If your save stands
  where the new map has no ground, **Continue** puts the party back at the chapter's start and keeps its progress. A save
  state made with the old pack is not loaded.
- Random battles are of **one to five enemies**, and they can leave an object behind.
- **Won battles pay zeni**, in both chapters.
- The chapters choose songs of the original game to suit the moment, and long captions are split into pages that fit
  the window.

### Other changes

- **HD picture:** fixed the empty face slot of a message window, stale rows at the bottom of the wide field view, the enemies at
  the two ends of a formation, and attack landscapes that could show in the original graphics in a chapter.
- **Levels:** a level never takes maximum HP away, the level wish goes past level 99, and the Kaioken's multiplier past level
  48 stays that of level 48.
- **Text:** long battle messages that name a pack's fighter wrap at a word and fit the window.

### Packs and downloads

- **`hd-pack.zip` is the one of 0.3.17**: nothing to download again if you have it.
- **Super Saiyan Goku HD** 1.0.0, **Super Saiyan Kaioken** 1.1.0, **Free progression** 0.4.1 and **Party-wide boosts** 1.1.1
  are unchanged since 0.3.16.

### Modding and development

New in the pack format since 0.4.0. Start from [Writing a story chapter](docs/mods/writing-a-chapter.md).

- **Maps** ([maps.md](docs/mods/maps.md)): field sets (a map's own tiles, colours and collision, painted from stamps;
  `mod-tileset`), up to 136 new blocks a map, interiors, objects shown or hidden by a story flag, and counters to talk across.
  `tools/mods/map-verify.py` checks art, walkable ground and places against each other.
- **Triggers and places** ([triggers.md](docs/mods/triggers.md), [shops.md](docs/mods/shops.md),
  [gravity.md](docs/mods/gravity.md)): doors, machines, shops with their own stock, prices and keeper, and a gravity capsule.
- **Scenes** ([scenes.md](docs/mods/scenes.md)): stills (`still`), story losses and battle objectives (`battle.lose`,
  `battle.hold`, `battle.until`, `battle.drain`), `gravity`, `leave`, `item.take`, `item.room`, `unit.fuse`,
  `party.restore`, `theme` and `chapter.complete`.
- **Chapters** ([chapters.md](docs/mods/chapters.md)): a level floor, levels from another chapter's save, wide battle power
  from the start.
- **Fighters and battles** ([tables.md](docs/mods/tables.md), [features.md](docs/mods/features.md)): `super_saiyan_card` for
  more characters with a KI cost, units that absorb ki or never run out of it, enemy drops and a loot pool, `battle_money`,
  a weighted object, and a pack's own battle backgrounds ([art.md](docs/mods/art.md)).

## 0.4.0 (2026-11-30)

### The first story chapter: The Boy from the Future

- **The story goes on after Namek.** About a year has passed when a huge ki falls toward Earth. This short chapter has its own
  wasteland map, random battles, forced story fights, new dialogue, items and moves, HD art for its new fighters, and a young
  man called Trunks. It is a fan story made as a data pack, played in Remastered; Classic is never changed.
- **Open to everyone.** You do not need to finish the game: the chapter is offered as soon as its pack is on.
- **What you need:** Remastered, `hd-pack.zip` installed, and **`story-trunks.ssdpack`** from the release (do not unzip
  it). On the Windows keyboard the game's **A** is the `X` key, **B** is `Z`, **X** is `S`, **Y** is `A`, **R** is `W` and **Start** is
  `Enter`; on Android use the touch buttons.
- **Data packs on the title screen.** In Remastered, press **Y** on the title (the strip at the foot says *Y Data packs*).
  On Android that is the **Y** touch button, or the touch **MENU**, then **Data packs**. No game has to be started.
- **Install and start it:**
  1. On the title, open **Data packs** (**Y**).
  2. The cursor is on **Install a pack...**: press **A** and pick the file. **On Windows**, pick it in the file window.
     **On Android**, pick it from **Download** in the system's file picker. The pack comes switched on, with the cursor on
     its chapter.
  3. Press **A** on the chapter, then **A** again on **New start** (everyone at level 48). Or move **Right** to **From a
     saved game** and pick one of your main saves: its levels, EXP and battle power, at least 48; items and money are the
     chapter's own; levels above 48 need the Free progression mod too. The game restarts once, straight into the story.
     There is nothing to apply first.
- **Coming back.** The game opens on the main story, also after Android closed it during the chapter: on the title,
  **Y** (*Data packs*), **A** on the chapter, **A** on **Continue**. It resumes from your last save in the chapter, or from
  its beginning if you never saved there. **Start again** replaces the chapter's save, after a confirmation. **Main game**,
  at the top of the chapter list, takes you back to the main story; in the chapter, open **Data packs** with **A**,
  **Menu**, **Options**, **R**, **Up**, **A** on the map, or on Android with the touch **MENU**.
- **Its own saves.** The chapter keeps its battery save, save states and per-slot options and cheats in its own folder
  (`saves\chapters\trunks\`). **Your main-story saves are never touched**; "From a saved game" only reads one.
- **At the end** the game goes back to the chapter's last save (to its start if you never saved), and a note says that the
  chapter is completed and how to leave it. The chapter gets a tick in the list. While a chapter reloads, its title offers
  neither **Edit saves** nor **Data packs**.
- **Tell us how it plays**: bugs, difficulty and ideas are welcome as
  [issues](https://github.com/JackRushante/DBZ-Super-Saiya-Densetsu-Rust/issues).

### Other changes

- **HD art:** the two fighters at the ends of a group of five enemies, when other fighters or a window cover part of them, are
  now drawn in HD instead of with the original pixels.
- **Questions on the Data packs screen:** the button under the cursor is the one drawn as selected. A chapter's questions
  start on their first choice; the ones that lose data (Start again, Apply, Main game) start on Cancel. With the touch
  controls the screen is drawn between them, so no button lies over a choice.
- **Data packs screen:** a pack of up to 2 GiB can be installed (the limit was 256 MB), the screen says "Installing..." and
  "Applying..." while it works, a refused file says why, and large packs open without reading all their pictures first.
- **Chapters on Android** start from the Data packs screen, and Restart, Change language and the setup pages stay in the
  chapter being played.
- **After a pack update**, Continue puts a party that a changed chapter map would strand back at the chapter's start, keeping
  its progress. A save state made with other pack data is not loaded, and the game says why.
- **Battle power above 16 777 215** (Free progression's level cap): it now stays with its character when knocked-out members
  are dropped or the Order screen sorts the party, and the hit and counter-attack chances no longer count such a fighter as
  the weaker one.

### Packs and downloads

- **`hd-pack.zip` is the one of 0.3.17**: nothing to download again if you have it.
- **Super Saiyan Goku HD** 1.0.0, **Super Saiyan Kaioken** 1.1.0, **Free progression** 0.4.1 and **Party-wide boosts** 1.1.1
  are unchanged since 0.3.16.

### Modding and development

New in the pack format. Start from [Writing a story chapter](docs/mods/writing-a-chapter.md), which uses
[`examples/story-trunks`](examples/story-trunks) as its worked example.

- **Chapters** ([chapters.md](docs/mods/chapters.md)): a cast that gives a character slot a new name, face, unit and level
  table; a `roster` for those who join later; levels from a main save; `needs_chapter`; map props (`[[map_prop]]`); the end of a
  chapter. A `chapters` list limits tables, messages, faces, map art, features and pose variants to chapters
  ([README.md](docs/mods/README.md)).
- **Scenes** ([scenes.md](docs/mods/scenes.md), a new page): the new commands `battle.with`, `item.give`, `chapter.end`,
  `battle.fleeable`, `unit.set` and `fly.to`. Enemies no longer flee a battle started by a pack's scene, a `join` puts the
  member in the party list, and a battle in a pack's scene no longer crashes the game.
- **Data** ([tables.md](docs/mods/tables.md), [maps.md](docs/mods/maps.md)): new objects, with a battle-only defence effect;
  a new unit's own class, defence, EXP and portrait; encounter zones with up to eight groups, picked at random; the map
  property `sprites_like`. Fixed: battles with new units, attacks, groups and pack maps run to their end, a party member of a
  unit with a borrowed sprite is drawn correctly, and `animation_like` accepts attacks 0 to 64 only.
- **Features** ([features.md](docs/mods/features.md)): `vegeta_obeys` and `super_saiyan_card`; a chapter's feature replaces
  another pack's global one while the chapter is played.
- **Art** ([art.md](docs/mods/art.md)): pose variants for one unit (`unit N`) and for the Mode 7 close-up of a special attack
  (`closeup`). New tools: `mod-map-art` (a map's HD tiles), `mod-pose-cuts` (art for poses cut by the screen's edge),
  `mod-art-audit` (missing poses and close-ups, and pictures drawn in another pose) and `mod-object-art` (placeholders).
- **Recompiled build:** there are new hooks, so run `recompile` again (the build scripts do it).
- GitHub issue forms for bug reports, chapter feedback and art contributions.

## 0.3.17 (2026-11-27)

### HD art

- **New `hd-pack.zip`: about 270 battle poses redrawn or drawn for the first time.**
  - Every battle pose of the original game now has HD art: 144 poses that were drawn small (with the original pixels) have their own
    drawing, among them knock-downs, guards and hits of the Ginyu Force, Frieza's soldiers, Appule, Bundt and Banan.
  - Super Saiyan Vegeta is golden-haired in every pose, guard and command screen included; the normal Vegeta keeps his black hair.
  - Poses that showed another character or the wrong colours are drawn again for the right fighter in his own palette.
  - Dende's portrait was an adult Namekian warrior; it is now Dende, a Namekian child.
  **Download it again**; the game installs it on the next Remastered launch. It works with 0.3.9 and later.
- **`xtask hd-catalogue`** (developers): extracts every battle pose and portrait the original game can draw straight from the ROM and
  checks the HD art against them (missing art, wrong character, wrong colours, wrong shape). See the README, "Developer commands".

The game itself is unchanged from 0.3.16.

## 0.3.16 (2026-11-27)

### Fixes

- **Free progression 0.4.1 (level cap): the story no longer lowers a character or gives him nothing at a high level.**
  - Piccolo's fusion with Dende and Goku's Super Saiyan (the game's form builder) keep the character's level and build the form on his
    curve: BP times `((L + 5) / 52)^3`, HP and KI times `(L + 5) / 52`, none of them below what he had. A Piccolo of level 80 fell back to
    48 with the form's numbers and a stale wide level and BP; the Super Saiyan followed the level only above 99, and now from 48.
  - The gifts of levels of Nail's fusion, Dende's fusion and Guru's unlocking are worth the same relative rise as in the original at the
    level the story gives them (6 levels at Piccolo's 100 are 16), so they are not nothing at level 100 and above. The floors and the
    other gifts are the original's.
  - Goku joins the last fight (and, if he is in the party, leaves the medical pod) at 11/10 of the mean of the party's three highest
    levels, never lower than he is, with his rows' stats; the last Frieza is made for the party with him in its three highest.
  - Porunga's level wish from the Item menu is no longer refused at level 47 or 48 with the level cap: it gives a level on the extended
    rows up to the cap, for the chosen member and for the party.
  Run `recompile` for a recompiled build. Remastered only; the pack without `level_cap` and Classic are unchanged.
- **Party-wide boosts 1.1.1**: Porunga's level wish for the party goes past 47 and 48 with the level cap (see above), and Guru's +50 percent
  no longer cuts a wide BP at 9 999 999 (with the level cap a member above 6 666 666 BP gets the whole rise; before it was lowered).
- **Save editor: members who are not in the party.** After the party's members the editor lists the characters who joined and wait outside
  the party (Krillin, Tien and the others while Piccolo is back, Dende, Nail...), marked "not in the party", edits and writes them back
  like the others. Their BP stops at 16 777 215 (the record's 24 bits: the BP's high part is kept by party position); their level may go
  to the cap. The bag's tab "Allies" is called "Ally cards", as it lists the cards of the allies.
- **Cards kept after a Game Over (#20).** Leaving the Game Over screen with a button and choosing Continue took one card from every
  stack of the bag (a story card such as Gohan's could be lost); New Game after a Game Over could carry the lost run's bag. The bag now
  lets go of the run at the Game Over screen, and Continue or New Game start from the save or the new list. Analysis and fix design by
  lming888.
- **Goku's portrait in the opening scene (#21).** In HD his face changed every 12 frames, drawn from the speed lines' pictures that share
  his palette; a portrait that shares its palette with other sprites is now drawn from its own picture. Analysis and fix design by
  lming888.
- **Talk and Look pressed fast (#22).** Opening the HD menu and choosing Talk or Look at once could drop the command and close the menu,
  or send a held A into the dialogue that opens; retries no longer burst frames and starve the audio. A held A or B stays masked until it
  is released. Contributed by denlai-mshk.
- **Super Saiyan Vegeta in the ending.** After the credits his HD sprite was the normal Vegeta's, with black hair, while the game draws
  him golden: his poses are now drawn from his Super Saiyan art, told apart by the palette. Three close-ups still have only the normal
  art.

## 0.3.15 (2026-11-16)

### Features

- **The touch MENU from a gamepad (Android, Remastered).** Select + Start held for two seconds opens the MENU, the one of the
  touch MENU button and the back key, with Restart game and Quit on its GAME page, so a player with only a gamepad (a handheld,
  a phone with a pad) can always reach them. While the two are held together the game sees neither; a press of one alone still
  reaches the game, 100 ms late. The MENU's windows work with the pad: the d-pad moves a frame between the buttons, A presses
  (Restart and Quit ask a second press), B goes back. While a gamepad hides the touch controls, a tap on the screen brings them
  back until a button of the pad is pressed. Classic keeps its own Select + Start (the Mode page). A desktop run has no MENU
  and is unchanged.
- **Options > Video > HD art: On or Off.** Off draws the original sprites and tiles in Remastered, so the Look (Crisp, Smooth or
  Pixel) applies to the whole picture: Off with Pixel is the original picture in square blocks. The art is loaded when the game
  starts, so the row takes effect at the next start (on Android MENU > Game > Restart game). Saved as `video.hd_art=0` in
  `ssd.settings`; older files keep the art on. `--no-hd-art` still turns it off for a run.

### Fixes

- The touch MENU opened by the back key while a gamepad (or Hide controls) hid the controls was not drawn: the game paused
  behind an invisible window. Its windows are now drawn whether the controls show or not.

## 0.3.14 (2026-11-16)

### Features

- **Options > Video > Look has a third value, Pixel (#19):** no filter, each pixel of the original picture a square block of whole
  pixels, beside Crisp (Scale2x, the smoothed diagonals; still the default) and Smooth (bicubic). The window shows it with linear
  filtering, so on a screen that is not a whole multiple of the picture (a phone, a window of any size) the blocks keep one size
  and only their edges are blended over about one pixel ("sharp bilinear"). The look applies where the HD art does not draw; the
  art is the same in the three looks. Saved as `video.look=2` in `ssd.settings`; older files keep their look. `--enhanced-look
  pixel` picks it for a run.

### Fixes

- **The Game Over screen can be left (#18).** The original's Game Over screen loops forever and reads no button: on the console
  only Reset left it, so a player without a keyboard (a gamepad or the touch controls on Android) was stuck there. In Remastered
  A, B, X, Y, Select or Start on that screen now goes back to the title, through the game's own code that follows the screen, and
  Continue loads the last save, as after a Reset. Run `recompile` for a recompiled build. Classic is unchanged.
- Free progression, level cap: the Porunga card gives a level past 47 (48 for Gohan) up to the pack's cap. The card has its own cap and
  copies the EXP of the next table row, which does not exist past the 48th. With the pack it now gives one level from its cap up, with the
  EXP of the next level on the extended rows and the level-up check (BP, HP and KI follow), shows the real level in its message, and
  is refused at the level cap. Below its cap, without the pack, or with `level_cap = 48`, nothing changes. Run `recompile` for a
  recompiled build. Remastered only.

## 0.3.13 (2026-10-29)

### Fixes

- Free progression, level cap: Goku no longer stops at level 48 in the spaceship's gravity trials. A won trial gives two levels by
  setting the first record's EXP to the start of the level two above, and the game read the table row of each level for it, which has
  no row past the 48th: the EXP became the bytes that follow the table (a few hundred) and the check found nothing to raise. With the
  pack the trial now reads the extended rows and goes on to level 999 (at the pack's cap). The EXP the gravity trials' last stage pays (effect `$52`) also
  carries past 24 bits into the EXP's high byte. Without the pack, or with `level_cap = 48`, nothing changes. Run `recompile` for a
  recompiled build. Remastered only.

## 0.3.12 (2026-10-29)

### Features

- **Free progression 0.4.0: the level cap is 999** (new parameter `level_cap`, 48 to 999, on the feature `free_progression`; absent,
  the game's 47 or 48 stays). The party's level-up goes on past the table on the curves of the game's own rows (BP `u^3`, HP and KI
  `u`, the EXP a level needs `u^2`, with `u = level + 5`, from each character's own last values; the party's HP and KI stop at 9 999),
  the enemies are made for the party's level up to 999, and Goku's Super Saiyan has a BP that follows his level in place of the fixed
  4 999 999. A level above 99 is a wide level in the mod state (`ssd.mods`, version 2) with the record's byte at 99; the EXP has a
  high byte there. Remastered only; run `recompile` for a recompiled build.
- **The save editor and the HD screens know the wide levels.** With a pack whose `level_cap` is set (Free progression 0.4.0) the save editor
  sets a level up to the cap for Goku to Vegeta on the game's own curves (BP = curve + the member's delta, a held key strides 10 and 100
  levels, the BP up to 9 999 999 999) and writes the wide level, the EXP's high byte and the BP's high part into the slot's mod state; without
  such a pack nothing changes. The HD Status screen shows the real level (three digits), the whole BP, the EXP with its high byte and the EXP
  to the next level past the game's table; the HD Save screen shows the leader's real level.

### Fixes

- Free progression, enemy scaling: the HP-threshold fights (Zarbon's first form, Frieza's first three forms, the Ginyu duel) keep the
  story's withdrawal and scene at a high party level. The floors the original asks the HP to reach (30, 300, 20 and 50 HP, and the
  Ginyu duel's 1 HP) are scaled with the enemy's HP, and a hit that would take a scaled enemy from above its floor to 0 leaves it at
  the floor, so that the fight no longer ends as a victory. Run `recompile` for a recompiled build. Remastered only.
- Party-wide boosts (`party-boosts.ssdpack`): with the switch of Guru, Launch or Porunga's level wish on, the game no longer asks which fighter to use
  it on after Use. The Items screen answers the question with the original's own keys, choosing the first fighter the original accepts the
  object for (one who is boosted or marked already, or at his level cap, is passed over), and the effect reaches the whole party at once.
  Without the pack, or with the switch at 0, the question is the player's, as before. Remastered only.

## 0.3.11 (2026-10-29)

### Features

- Save editor (Enhanced): on the title screen a small strip says "Select  Edit saves". Select opens the three slots; A opens one on
  its pages (L and R walk them). Party: each member's level and battle power, with Left and Right (a held key accelerates the BP by
  x10, x100, x1000); the max HP and KI and the EXP follow the level as the game builds a record, and the level stops at the
  character's cap. The BP is kept as what it is over the game's own table for the level (shown as "+3000 over the game's"), so
  changing the level carries it along, and the game's level-up, which adds the table's rows, keeps it on every later level. Y puts the
  BP back to the table's value. Bag (All, Allies, Tools): the count of each stack (0 removes it, 99 is the top), X adds an object from a
  picture picker (a story object asks first, with the cursor on Cancel), Y removes a stack. Start (or B after a change) asks
  "Write / Discard / Keep editing"; a write goes through the game's own slot format (mark, checksum, backup copy), re-keys the slot's bag,
  cheats, options and mod state, and gives the slot the CHEATS badge. Chapter saves are not edited.
- **Party-wide boosts** (`party-boosts.ssdpack`, not canon): in a battle the Guru object (BP +50 percent), Porunga's second wish (+1 level)
  and Launch's normal effect (the favourite attacks; its one-in-four alternative effect is left as it is) work on every fighter of
  the party, each by the game's own rules (the level cap, the refusals); the object is used up once. The new named feature
  `party_boosts` (`guru`, `porunga_level`, `lunch`). Remastered only.

- **Free progression 0.3.0**: the enemies are made for a level set by two offsets from the party's, `random_offset` for the random
  battles and `boss_offset` for every other battle (the story, the bosses, the scripted fights), each -10 to +10 levels; the pack
  gives -3 and +3, so random enemies are 3 levels under the party and the bosses 3 over it. The game tells them apart by the road the
  battle took (the random pick of the zone's group, or not). `enemy_scaling` takes either the offsets or the old `difficulty`; a
  pack written with `difficulty` alone (the 0.2.0 release) plays exactly as before. Remastered only; run `recompile` for a
  recompiled build.

### Fixes

- The Enhanced picture of the field no longer hitches when a map tile comes into view (issue #15, pull request #16 by lming888). The
  tiles of the map's art are read ahead on a thread (plain `std`) and kept by last use within one memory budget (`TILE_BUDGET`,
  256 MB), the tile used longest ago going first, instead of the whole cache being dropped at 48 tiles. A tile that is not ready is
  still decoded on the spot, so the picture is the same; at `--hd-scale 4` the tile files are no longer resized. Enhanced only.

### Performance

- The window's frame in Enhanced mode costs the longer of the game's work and the HD picture's, not both: at normal speed the picture of a
  frame is now drawn on its own thread while the next frame runs, and shown one frame later. The new Video row Latency chooses it
  (Smooth, the default) or the old draw-then-show (Low). On the test PC a frame at normal speed takes a quarter to a third less
  time. The thread is kept for the whole run instead of started for every frame (and, on
  Android, named to the system's performance hints with the others).
- The game's own picture, which Enhanced mode throws away and draws again in HD from the render log, is no longer drawn at any speed (it was
  only skipped when fast-forwarding), and its copy is skipped too. It is drawn again for a recording, a verification, a screenshot of the
  original frame, after a state load or a reset, and whenever the HD picture cannot be drawn.
- The Enhanced picture is drawn faster, with the same pixels (checked picture by picture against the build before, on the battle and
  wander replays). The 4x picture is made in one pass that doubles twice and writes straight into the finished picture, in loops the
  compiler turns into vector code on PC and on the phone, so the half-size middle picture is never written out; the picture's buffers
  are reused from one frame to the next instead of being taken from the system every frame; the art of the backgrounds is copied a row at
  a time where it is shown in the game's own colours; the colour lookup for recoloured art, the gathering of its colour pairs and the
  passes over the frame's records are cheaper and use all the workers; and the passes work in bands of rows, about one for each worker,
  not one job for each row. On the test PC the 4x 16:9 picture without art takes 0.9 ms a frame instead of 1.6, and with the art 6.4 ms
  instead of 8.1 (mean over the first 3000 frames of the battle and wander replays).

## 0.3.10 (2026-10-28)

### Fixes

- Using an object from the HD Items screen no longer freezes the game for about two seconds when the bag holds two or more stacks.
  The plan that stages the stack pressed the original's keys back to back, the original ignores a key that comes within three
  frames of the one before, and each lost key waited 150 frames before it was pressed again (327 frames in all, about 60 now). From the
  Use on, the original's own screens (who the object is for, its message) are still the player's, as before. Enhanced only.

## 0.3.9 (2026-10-28)

### Features

- HD Save screen (Menu > Save): the three slots show what each holds (the party's portraits, the place, the leader's level, the money and
  the items) beside a strip for the game you are in; an empty slot says so, and A on a slot that holds a game asks "Overwrite slot 0N?"
  with the cursor on No. The original's first "Save?" question is gone: the HD answers it itself, and the original's own Save writes the slot
  (so the bag, the cheats and the mods keep saving with it). Enhanced only.
- HD Order screen (Menu > Order): the party in its slots with a portrait and a number each, slot 1 labelled as the one that leads
  on the map. A grabs a member, Up and Down carry it to its new place, A drops it, B undoes the last move (or goes back when nothing
  was moved), and "Apply order" has the original's own Order screen take the members one by one in the new order, so the game
  writes the order itself. Enhanced only.
- HD Status screen (Menu > Status): the original's two pages on one screen. The party is at the left (portrait, LV, HP and KI bars
  with figures, nine slots, a count like 5/9) and the member under the cursor at the right (big portrait, class kanji with its
  reading and meaning, HP, KI, BP, PLA., EXP, the EXP to the next level, and every technique with its KI cost). Up and Down
  change the member, B goes back and Start closes the menu. Read-only. Enhanced only.
- The HD Cards screen (Enhanced): the Menu list's Cards shows the hand of five drawn big from the game's own cards, dealt one
  by one as the original deals them, with a cursor over it (Left and Right), the kanji named with its reading and meaning,
  the attack and defence numbers (a Z counts as 10) and the party members the card favours (+25% battle power, the battle's
  own rule), with a help line in plain words. B goes back to the Menu list and Start closes the menu.
- HD Text screen (Menu > Text): the five message speeds drawn like the Options sliders, with a sample line that writes itself at the speed under
  the cursor; it is the same setting as Options > Gameplay > Text speed. A keeps the speed (the original's own Text screen takes it), B
  leaves the old one. Enhanced only.
- The HD pack carries Super Saiyan Goku's new art: his 27 battle poses with the hair standing up past the box of the original
  sprite, in the pack itself, with no mod needed (the `ssj-goku-hd` mod becomes redundant; Super Saiyan Kaioken keeps its
  Kaioken poses while the Kaioken is on). The pack can now hold pose art bigger than the original sprite's box (pose variants,
  `variants/` in `hd-pack.zip`); a data pack's variant of the same art wins over it. Download the new `hd-pack.zip` and install it
  again (the game does it on the next Enhanced launch). Enhanced only.

### Fixes

- HD portraits: Yamcha's corner portrait was a battle-worn Goku and is now Yamcha, Vegeta's showed only his forehead and now
  shows his face, and the Saibaman's picture has the bright green of the original. In the new `hd-pack.zip`.

## 0.3.8 (2026-10-28)

### Features

- Super Saiyan Goku HD, a new mod (`ssj-goku-hd.ssdpack`): the Super Saiyan Goku's 27 battle poses redrawn with his hair
  standing up, past the box of the original sprite, which kept it flat and cut it at the top. Super Saiyan Kaioken 1.1.0
  redraws its 27 Kaioken poses on that art (switch both on).
- Language packs (#12, contributed by @lming888 in #13): any `<code>.tsv` in the data folder is a language, with an
  optional `ui-<code>.tsv` for the HD menus and a `#name` / `#font` header; the first-launch picker and Options >
  Accessibility > Language list English and every language found. The choice is kept as its code (the old Hong Kong
  setting is carried over once). Enhanced only.
- Pose variants in every frame: a data pack's `[[pose_variant]]` takes `when = "always"`, drawn whenever the battle draws
  that pose, so a pack can replace any battle pose with bigger art. A `kaioken` variant of the same art wins while the
  Kaioken is on. Enhanced only.

### Fixes

- A long language name no longer runs past its button: the first-launch picker cuts it with an ellipsis to the room its
  button has, measured in the font it is drawn with (a Chinese name by its own glyphs), and the Options' Language row cuts
  the name shown by its cycler when the names do not fit side by side. A translation under a file name that is not a
  language code (`zh_TW.tsv`) is said in the log with the name it should have (`zh-tw.tsv`). Enhanced only.

## 0.3.7 (2026-10-27)

### Features

- Turbo option for held buttons, e.g. the ki training (#9): Options > Controls > Turbo makes a held A (or A and B) press and
  let go again 15, 20 or 30 times a second, for the keyboard, a gamepad and the touch buttons. Off by default; Enhanced only.

### Fixes

- The Gohan card can be called from the HD Items screen in the first Raditz battle (#8, contributed by @lming888 in #11):
  the original makes the story's Gohan usable there (the one way to hurt Raditz), and the HD list now follows that rule,
  on PC and Android. Enhanced only.
- Shop Sell list shows each stack's count (#10): the original lists a stack as one row, so a tag beside the price box now
  shows its units as the Item screen does (`×03`). Selling is fixed in Remastered too: a sale took a unit of the last
  object in the list instead of the one sold, and the row of a stack with units left vanished from the Sell screen at the
  first sale. A sale now takes one unit of the stack chosen and the row stays until the last unit is sold. Enhanced only.

## 0.3.6 (2026-10-22)

### Fixes

- **Porunga**:
  - A Porunga from the item spawner had no wish points (the game gives 150 with the object, 50 a wish): the wishes wrapped
    and never ended, and the wish window stayed with nothing left to choose. A Porunga without its points gets the game's
    (yours too).
  - Using Porunga from the HD Item screen could take another object away (the one after it in the list): the list is now
    held still while an object is in use, so a wish that changes Porunga's points finds Porunga where it was.
  - Remastered: the cursor and the marks of the wishes used are on the right lines (the game put them one line low, on
    the second wish's the third, on the third's an empty line). Classic is unchanged.
- **Save states keep the bag and the cheats**: a state (F5, the touch MENU's Save state, and the state kept when Android
  sends the game to the background) writes the HD bag and the cheats beside it (`slotN.hd`), and loading it brings them
  back. Before, a state loaded in a battle showed the game's old Item list and the cheats went back to the save's.

## 0.3.5 (2026-10-22)

### Fixes

- **Every object used from the HD Item screen was the first one of the bag** (Turtle, for example): the game reads the
  object under its own cursor when the cursor moves, not when A is pressed. The HD now moves the game's cursor onto the
  object it chose before Use, with the game's own arrows, on the map and in a battle.

## 0.3.4 (2026-10-22)

### Fixes

- **Using an object from the HD Item screen** (on the map and in a battle): the HD presses only the original's Use, and
  whatever the object asks next is yours, on the game's own screens: the fighter it is for (Turtle, ChiChi, Oolong, the
  healers), a card to change, Porunga's wishes, the lines of a message (Launch, Korin, Guru, Shenron). Before, the HD
  answered those by itself and covered the game's screens again: in a battle the use stood still for 10 to 25 seconds or
  never ended.

## 0.3.3 (2026-10-22)

### Fixes

- Using an object from the HD Item screen (in a battle or on the map) no longer stands still for two seconds after the
  choice: the press that picks Use or Drop waits for the original's window to be ready, not for a fixed two seconds.

## 0.3.2 (2026-10-22)

### New

- **Install a pack...** on the Data packs screen (Options > Gameplay > Data packs): pick a `.ssdpack` file with the system's
  file picker (Android) or the file dialog (Windows), and the game copies it into its mods folder and lists it, without a
  restart. It replaces the HD pack's button as the way to install a mod on Android.

## 0.3.1 (2026-10-22)

### Fixes

- Remastered: the normal Goku was drawn with the Super Saiyan's art in battle (golden hair from the first fight on), since
  the Super Saiyan set now has more poses than the normal one. The Super Saiyan art is drawn only while Super Saiyan Goku is
  in the party.

## 0.3.0 (2026-10-22)

The first release with data packs (mods), the first two mods and the Android APK.

- **Free progression is under test**: it plays through the early chapters in our runs, but the balance of the scaled
  enemies (a boss can be much harder or much easier than in the original) has not been played end to end yet. Save often
  and switch it off in Data packs if a fight goes wrong.
- **Android performance can be improved a lot**: the game runs the original machine cycle by cycle on one core, and the
  phone's system decides how fast that core may run. On a recent phone x1 is steady, x4 is about 220 frames a second, and a
  long session warms the phone and drains the battery more than it should.

### Data packs (mods)

- **Data packs** change the game in Remastered mode from files in the `mods` folder (a folder with a `pack.toml`, or a
  `.ssdpack` zip): maps made in Tiled, scenes and dialogue in a script language, text, units, attacks, encounter groups,
  the level curve, HD art of faces, maps and poses, chapters with their own saves, and named features. Classic is never
  changed by a pack, and a pack holds no code. The format is in `docs/mods/`.
- **Options > Gameplay > Data packs**: the packs of the folder, each on or off, in an order you choose, with their details
  and the reason a pack is refused (made for another ROM, missing a pack it needs, too big). Apply restarts at the title.
- **Chapters**: a pack's chapters are listed at the title, each with its own saves; Unlock chapters (Cheats) opens them all.
- A `.ssdpack` file carries its HD art (unpacked once into the cache). On Android a mod is installed with the HD pack's
  button (Options > Game > Install the HD pack): the game recognises a data pack and puts it in its mods folder.
- A save made with packs keeps their state (extended flags, battle power above the original's limit) in a file beside
  it (`ssd.mods`), so the original save stays readable by Classic.

### The first mods (separate downloads)

- **Super Saiyan Kaioken** (`ssj-kaioken.ssdpack`, not canon): Goku can use the Kaioken while he is a Super Saiyan, up
  to x10; while both are on, each move costs 10% of his maximum HP. It comes with the Super Saiyan poses redrawn with the
  red and gold aura.
- **Free progression** (`free-progression.ssdpack`, **under test**): the story moves on events, never on levels or battle
  power (Raditz comes after the opening's events, random battles never stop on a level, the recruits wait for the
  Saiyans, the Super Saiyan and the Ginyu fight follow the story), and every enemy, bosses included, follows your party's
  level, with a difficulty of easy, normal or hard (the `difficulty` line of the `pack.toml` inside
  the `.ssdpack`, which is a zip). Fights the story wants you to
  lose stay lost.

### New

- A screenshot (F12, or the debug panel's Save screenshot and Save 1x frame) now writes the machine's
  state beside the picture, named the same with `.ssdstate`, so the moment can be played back headless
  (`xtask shots --state-in`). The PNG is deflate-compressed.
- **Android**, from play on phones:
  - The touch controls keep clear of each other and of the picture on short screens (split screen, a window, a
    foldable's halves).
  - Touch options: **Picture** (Standard, Large, or Full screen with the controls floating over it) and **Show FPS**
    (the frame rate and the sound's health at the top).
  - The touch MENU has a GAME page: **Restart game** and **Quit**, each on a second tap.
  - The touch MENU's **State slot** picks the slot of Save state and Load state (1 to 4).
  - An HD picture fills the area it is given at any size.
- **Item spawner** (Cheats): any object into the bag, with its description and how many (up to 99). Story objects
  (the Dragon Balls, the Dragon Radar, Gohan...) are red, come one at a time and ask first, since they can break the
  story. A game that uses it carries the CHEATS badge.
- **Zeni gained** (Cheats): x1 to x10 on the zeni from selling and from the story's events (the game pays none for a
  battle), at most 999 as ever.
- **Cheats in battle**: F3, or the touch MENU's Cheats in a battle, opens the Cheats screen over the fight; a change
  applies at once and the story fights' own rules stay as they are.
- **Story fix (Remastered)**: in the Saiyans' chapter, Piccolo reaching level 9 (Gohan level 10 without him) no longer
  kills Krillin, Yamcha, Tien and Chiaotzu before they are recruited, nor stops the random battles: with more EXP or
  long training the story no longer runs ahead. Walking into the Saiyans before recruiting them still costs them, as
  in the original. Classic is unchanged.
- The Windows launchers find the game's data under `SSD_DATA_DIR` when it is set, as the game does.
- **Translations** supplied by the player: with a translation's files in the data folder (the game's text keyed by
  `xtask text-dump`, the HD menus' words and a font), Enhanced draws the story, the battle messages, the names and the
  HD menus in that language, asks for the language on the first launch and has a Language row in Options >
  Accessibility (and `--lang`). Nothing is bundled: without the files nothing changes. The first one supported is
  Traditional Chinese (Hong Kong).
- Android: the release build is signed when `SSD_KEYSTORE_PROPERTIES` names a key kept outside the repository.
- Android: the app has its icon, the four-star Dragon Ball in pixel art (adaptive, round and themed).

### HD art

- **Super Saiyan Goku** is drawn from his own art everywhere: in battle (all of his poses, the ki moves and their
  close-ups included), on the field and in the menus.
- The Saiyans' flight toward Earth: Nappa and Vegeta in the burst are drawn in HD (they were the original pixels), and
  Vegeta flying beside Nappa in the scanner scene is redrawn on-model.

### Fixes

- The bag: Porunga, the card changers and the other state objects stack like any object (a saved bag joins its stacks
  when it is loaded), and the battle's Item list is the HD bag, with every object and its count.
- Android: the app tells the system it is a game (game mode, performance mode where the phone has it) and gives it
  performance hints each frame; the Remastered picture is reused when nothing changed. On the test phone x4 went from about
  185 to about 225 frames a second.
- On a phone whose screen lowers its refresh rate when idle, the game keeps its speed (it fell to about 24 fps) and the
  sound no longer crackles: the playback speed is bent by at most 0.5% to keep the sound queue steady.
- The system bars stay hidden on Android 11 and later.

## 0.2.0 (2026-10-16)

### New

- **Options screen** (the Menu list's Options entry), saved with the game or kept for this PC as each page says:
  - **Difficulty**: Easy, Normal and Hard presets over the Cheats screen's numbers (Easy and Hard mark the save with
    the CHEATS badge).
  - **Gameplay**: five text speeds (Slowest to Fastest, the same setting as the Menu's Text entry), message auto-run,
    faster battle animations (x2 to x4, the outcome unchanged), random encounters.
  - **Video**: window or fullscreen, scale 2x to 8x, crisp or smooth look, 16:9 or the original 4:3, scanlines, a CRT
    filter and V-sync, applied at once with a Keep or Revert question.
  - **Audio**: volume, stereo or mono.
  - **Controls**: every button and shortcut remappable on the keyboard and on a gamepad.
  - **Accessibility**: larger text, high-contrast menus and a colour-blind-safe cursor.
- **Screenshots**: F12 (remappable) saves the picture as a PNG in `Pictures\DBZ SSD Recompiled\`; the debug panel can
  also save the original 256-pixel frame.
- **Fast-forward**: x8 keeps its full speed on a typical desktop.

### HD art

- About a hundred new character poses: Vegeta's story poses, battle fragments, small figures of the story pictures.
- The town rooms (houses, shops) in HD, with the same furniture drawn the same way in every room.
- Snake Way, King Kai's planet and the Shenron summoning drawn in HD.
- A redrawn Saibaman portrait, closer to the anime.
- The last field effects, the title's Mode 7 planes, the credits frame.

### Fixes

- Talk and Look in front of a character no longer leave the command window on screen for seconds.
- A dialogue portrait is never drawn half from another character's art.
- A field figure is never drawn half from HD art and half from the original's pixels.
- Purple blobs under some characters' feet removed.
- The Shenron summoning scene no longer turns dark with the dragon's body missing.
- A crash of the Remastered mode on King Kai's planet.
- The HD text font no longer switches off; Use in the Item screen works like the original; the map art is drawn right
  after leaving a building.

Known issues and the roadmap are in the README. The Android port is in progress and not part of this release.

## 0.1.0 (2026-10-14)

First public build: the original game verified frame by frame (Classic), the static recompiler, and the Remastered
mode with HD art, 16:9, HD text, the new menus, the bag and the Cheats screen.
