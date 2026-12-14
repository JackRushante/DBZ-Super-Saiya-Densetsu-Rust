# Themed music

A chapter can say what kind of moment is on the screen, with a **theme**, and a **music pack** can give a theme a recorded
track. Without music packs, the theme plays a song of the original game, so a chapter is complete with none at all.
In the main story the original's own songs stand for five of the themes, so a music pack's tracks replace them there too
("The original's songs in the main story"). Like every pack, both work in Enhanced mode only.

## The themes

| Theme | For |
|---|---|
| `recap` | a chapter's opening, a jump in time |
| `story` | long talks |
| `field` | walking on a map |
| `battle` | an ordinary battle |
| `boss` | a battle against a main enemy |
| `tension` | an enemy shows itself, a chase |
| `sad` | a defeat, an illness |
| `victory` | a battle won, from the game's victory song on |
| `menace` | the villains' scenes: dark, slow, anguished |
| `hype` | a turn for the better, a hero's power-up |
| `title` | the title screen and the saved games reached from it |
| `cell` | Cell: hunting, absorbing, changing form |
| `room` | training in the Hyperbolic Time Chamber |
| `games` | a tournament and its fights |
| `awakening` | a new power breaks out |

`title` is a track alone: no cue, `theme` command or fallback names it, and it needs no chapter pack. With it, the
title's own songs are not sent and the track plays from the title through the saved games (whose own song is kept back
until they are left); without it, and in Classic mode, the original's title music plays. A chapter's session has no title.

`story`, `field`, `battle`, `boss` and `victory` are also the themes of the original's songs in the main story, where no
chapter pack or cue is needed: a music pack with one of them is enough.

## A music pack

Players who only want their own tracks use the kit in `tools/music-kit` (the `music-kit` folder of the Windows
download): it writes the pack below from files named after the themes.

```toml
[pack]
id = "my.music"
name = "My music"
version = "1.0.0"
game = "A8CF4F2A"

[music]                     # optional, and so is each key: a sound closer to the console's
bits = 8                    # 4 to 16 bits a sample
rate = 16000                # 4000 to 48000 samples a second

[[track]]
theme = "boss"              # one track a theme, in the whole set
file = "boss.ogg"           # Ogg Vorbis, mono or stereo
loop_start = 12.5           # optional, in seconds: where the loop goes back to (default: the start)
loop_end = 83.0             # optional: where the loop ends (default: the end of the file)
volume = 80                 # optional, 0 to 200 percent (default 100)
```

The pack is a folder with `pack.toml` and the files, or the same as a `.ssdpack` zip with `pack.toml` at the zip's root
(`cargo run --release -p xtask -- mod-build <folder> <id>.ssdpack` checks and writes it). It is installed, listed and
switched on and off on the Data packs screen like any other pack (`README.md`, "Installing a pack"). For a theme with no
track in any pack, the track that is playing goes on (not in a battle, see "What is heard"); with none playing, the theme
keeps what it has without music packs. A file that does not decode is left out, with a warning in the log.

A pack of tracks alone is not part of the game's data: it does not change the set's id, so saves, save states and replays
are the same with it on or off.

While a theme's track plays, the game's music is silent and its sound effects are heard. The track fades in, loops, and
fades out when the moment ends. It follows the Volume and Output options.

### Recordings stay private

The repository, the releases and the public export hold no recorded audio: `publish-check` and `export-public` refuse
audio files. A pack with music that its maker may not hand on (a cover, a recording of someone else's work) is for that
maker's own mods folder only. Keep its sources outside the repository, or under `private-packs/`, which the export leaves
out.

## When the themes play

A chapter pack names a file of cues:

```toml
[[themes]]
file = "themes.toml"
```

```toml
[fallback]                  # the original's song of each theme without a track
recap = 5
boss = 6

[[map]]                     # walking on these pack maps (64 to 127)
maps = [65, 71]
theme = "field"

[[scene]]                   # these pack scenes (82 to 255)
scenes = [82]
theme = "recap"             # or "off": the game's own music, over the map's theme

[[battle]]                  # the battles of these encounter groups of the pack (112 to 255)
groups = [112]
theme = "boss"
```

Inside a scene, the command `theme <name>` changes the theme from that point (`scenes.md`): `theme off` for the game's own
music, `theme auto` to go back to what the cues say. It holds until that scene ends; a battle of the scene has the
battle's theme, and the command's is back after it.

The theme of a moment is the first of these:

1. **In a battle** (`game_mode` 2, 4 or `$0C`, the stage of some attacks and power-ups): the theme of the encounter group; else `battle`, for any other group of the pack and for any battle on
   a pack map. From the game's victory song to the end of the battle the theme is `victory`. A battle of the original on an
   original map has no theme in a chapter's session; in the main story its song gives it one (see below).
2. **In a scene:** the last `theme` command of the scene; else the cue of the scene's number.
3. **On a pack map:** the map's cue.

The menus' own full screens (the party's Status page, `game_mode` 3) are no moment of their own: a track that plays
goes on there, on a map and in a battle. The menu's other screens are drawn over the map or the battle, whose theme they
keep. Without a track, nothing differs from the game.

A map, scene or group takes one theme in a session, and a theme one fallback: two files of one session that disagree,
of one pack or of two, are refused.

### Cues of a chapter

A chapter has the whole range of scene and map ids (`README.md`, "Chapter scope"), so scene 82 of one chapter is not scene
82 of another. A `[[themes]]` entry takes `chapters` as a `[[scene]]` entry does: a session has the cues and fallbacks of
the files that apply to it, and a file limited to chapters is in their sessions alone. Files of different sessions may give
one id different themes.

```toml
[[themes]]
file = "themes.toml"                         # the fallbacks, in every session

[[themes]]
file = "themes-cell.toml"                    # the cues of "Perfect Cell" alone
chapters = ["cell"]
```

A place that two chapters share (one map that both cross, a tables file of both) is given in each chapter's file.

## A theme that stands in

A value of `[fallback]` is a song's number or **another theme's name**:

```toml
[fallback]
menace = 12
cell = "menace"             # `cell` stands in for `menace` until a pack has a track for it
```

Such a theme plays its own track if a music pack has one, else the named theme's track, else the named theme's fallback
song (the game's own music when that theme has none). It is one step only: a theme that names a theme which itself names
a theme (or itself) is refused, and so are an unknown name and `title`.

## What is heard

- The theme has a track: the track.
- Else, outside a battle and with a theme, a track is playing: it goes on without a break. Where there is no theme, the
  track ends.
- In a battle (`battle`, `boss`, `victory`, whatever the group's theme) a track is never carried over: for a theme with
  no track the one that plays ends, and the rules below apply, so an ordinary battle has the original's battle song
  instead of the map's track.
- Else it has a fallback song that the loaded sound bank holds: that song. Without music packs this is always so.
- Else, and where there is no theme: the game's own music.

The songs of the original, by the number a fallback takes, and the sound bank they play with:

| Song | Where the original plays it | Bank |
|---|---|---|
| 1 | battle | battle |
| 2 | victory | battle |
| 3 | world map | field and battle |
| 4 | town | field |
| 5 | story interlude | field |
| 6 | the last fight against Frieza | battle |
| 7, 9, 10, 12 | other maps | field |

A fallback whose bank is not loaded is not played: the game's own music stays. So a theme heard both on the map and in a
battle needs a song of the right bank for each, or a track.

## The original's songs in the main story

The main story has no cues of its own, and a chapter pack is not needed in it: its moments take their theme from the song the game
asks for, by the table above:

| Song of the original | Theme |
|---|---|
| 1, in a battle | `battle` |
| 6, in a battle | `boss` |
| 2, in a battle, and until the battle ends | `victory` |
| 3, 4, 7, 9, 10, 12, on the map | `field` |
| 5, in the story's transitions | `story` |

If a music pack has the track of that theme, the track plays in place of the song; the game's music is silent and its
sound effects are heard. The rules of "What is heard" hold, with these differences:

- A theme with no track, and a song that has no theme (the jingles, the encounter's sting, the title's saved games), keep the
  game's own music exactly as without music packs. There is no fallback song and no stand-in: a `field` track does not
  go on into the interlude, whose own song plays, and in a battle a track is never carried over from the map.
- A stop or a fade that the game asks for ends the track, which does not start again before the game's next song.
- The Status page (the menus' full screen) keeps the track that plays, as everywhere.
- Without a track of any of these five themes the main story is not touched at all: saves, save states and replays
  are the same as without the music pack.

In a chapter's session none of this applies: its cues, fallbacks and tracks decide, and a battle or a map of the original
keeps the game's own music, as before. Where a chapter pack's cues give a theme to a map of the main story, that theme
holds there and the songs give way to it.

## The examples' cues

`examples/story-trunks/themes.toml` gives every session these fallbacks: `recap` 5, `story` 4, `tension` 12, `boss` 6,
`menace` 12, `hype` 5. The cues of each chapter are in its own file: `themes-trunks.toml`, `themes-androids.toml` and
`themes-cell.toml`, each limited to its chapter; the main story has none. `field`, `battle` and `victory` keep the game's own music in the chapters (in the main story a music
pack's tracks of these themes replace the original's songs). `cell`, `room`, `games`
and `awakening` stand in for `menace`, `tension`, `boss` and `hype`.
