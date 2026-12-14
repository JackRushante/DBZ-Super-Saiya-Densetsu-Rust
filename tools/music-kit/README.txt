Make your own music pack
========================

The game ships no recorded music. Without a music pack it plays its own songs. This kit turns audio
files that YOU own into a music pack, for your own use. Do not share a pack made of music you have
no right to share.

STEPS
  1. Put your audio files in the "tracks" folder. Name each one after the theme it plays, for
     example "boss.mp3" or "title.ogg" (list below). One file a theme. Give as few or as many as you
     like. Accepted: ogg, mp3, wav, flac, m4a, opus.
  2. Windows: double-click "make-music-pack.bat".
     Linux, macOS, Termux: run  bash make-music-pack.sh
     You get "my-music.ssdpack" in this folder.
  3. In the game (Remastered mode), on the title press Y (the A key on a keyboard) to open
     Data packs, choose "Install a pack..." and pick my-music.ssdpack.
     On Android, copy the file to the phone's Download folder first.
  4. Press X (the S key on a keyboard) to apply. The game restarts at the title.

Only one music pack can have a theme: switch any other music pack off. To change your music, change
the files in "tracks", run the script again and install the new pack the same way.
A music pack does not touch your saves.

FFMPEG
  Ogg Vorbis files are taken as they are. Every other format (and Opus) is converted with the free
  program ffmpeg. If the script says it is missing:
    Windows: get it from https://ffmpeg.org/download.html and put ffmpeg.exe in this folder.
    Linux: install the "ffmpeg" package.   macOS: brew install ffmpeg
    Termux: pkg install ffmpeg zip

WHEN EACH THEME PLAYS
  The title theme plays on the title screen. In the original game's story, five themes replace its
  own songs: battle (its battle song), boss (the last fight against Frieza), victory (its victory
  song), field (the world map, the towns and the other maps) and story (the story's interludes). All
  the themes play in the story chapters (a separate data pack).

  Theme    When it plays                                        What fits
  -------  ---------------------------------------------------  --------------------------
  title    The title screen and the saved games list            grand, your opening theme
  recap    A chapter's opening, a jump in time                  calm, narrating
  story    Long talks                                           gentle, quiet
  field    Walking on a chapter's maps, indoors too             light, adventurous
  battle   An ordinary battle                                   fast, energetic
  boss     A battle against a main enemy                        heavy, high stakes
  tension  An enemy shows itself, a chase, a cave or a lab      suspense, uneasy
  menace   The villains' scenes                                 dark, slow, anguished
  hype     A turn for the better, a hero's power-up             rising, triumphant
  sad      A defeat, an illness (no current chapter uses it)    slow, melancholic
  victory  A battle won                                         short fanfare, joyful
  cell     Cell hunts, absorbs, changes (else: menace)          cold, creeping
  room     Training in the Time Chamber (else: tension)         hard, solemn
  games    A tournament and its fights (else: boss)             big, driving
  awakening  A new power breaks out (else: hype)                explosive

  A theme you leave out keeps the game's music. One exception, in the story chapters: outside
  battles, a track of yours that is already playing may go on into a moment that has none.

THE PROJECT OWNER'S PICKS
  What the maintainer uses, from the anime's score by Shunsuke Kikuchi (titles only: find them
  yourself, nothing is distributed here). The same file can serve two themes.

  title    "Cha-La Head-Cha-La", the TV opening
  recap    M710 "Prologue & Subtitle I"
  story    M710 "Prologue & Subtitle I" (same file as recap)
  field    M705, the "Cha-La Head-Cha-La" variation for flying
  battle   M1307
  boss     the series' battle theme often titled "Dragon Ball Z Battle Theme (Fight Music)"
  tension  M728 "Raditz's Theme"
  menace   M727 "Vegeta's Theme"
  hype     M1525 "The Tragic Battle" (same file as sad)
  sad      M1525 "The Tragic Battle"
  victory  left out: the game's own fanfare plays

LOOP POINTS AND VOLUME (optional)
  A track repeats from its start to its end. To change that, or to make one louder or quieter, add
  a line to "loops.txt":
    theme  start  end  volume
  "start" is where the repeat goes back to and "end" where it jumps back (seconds); "volume" is a
  percentage from 0 to 200. Write "-" to keep the default. Example:
    boss  12.5  83  80
    sad   -     -   120

Full reference of the pack format: docs/mods/music.md in the project's repository.
