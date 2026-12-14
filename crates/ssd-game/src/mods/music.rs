//! Themed music (`docs/mods/music.md`): which theme the moment has, and what the game's sound program plays for it. The
//! cues are an item of the image (`ssd_mod::music`); in a chapter's session, without it nothing here reads or writes
//! anything. In the main story the cues are not needed: see "The original's songs" below.
//!
//! **The game's sound.** `04:85A1` queues a command for the music port (`$2140`) in `$1306`; `04:8514`, run from the NMI,
//! sends it (and clears it). The effects have their own queue and port (`$2141`), so the music can be silenced alone. A
//! command below `$80` is a song, `$84` fades the music out. [`send_wrapper`] runs at `04:8514` and changes only `$1306`
//! (and its repeat counter `$1308`) before the original sends it.
//!
//! **The moment.** In this order: a battle (`game_mode` 2, 4 or `$0C`) has the theme of its encounter group, or `battle` for any
//! other group of a pack or battle on a pack map, until the game's victory song; a running scene has the theme of the last
//! `theme` command, else the one the cues give its number; the field of a pack map has the map's.
//!
//! A menu's own full screen (`game_mode` 3, the Status page) is no moment: a track that plays goes on there.
//!
//! **What plays.** A theme whose track the host has ([`host_write`]) silences the game's music: the host plays the file
//! ([`playing`]). For a theme it has no track for, the track that is playing goes on, except in a battle: there it
//! ends, so a battle never carries the map's track. A theme that stands in for another (the cues' fallback names it) has
//! its own track first, else that theme's track, else that theme's fallback song. With no track playing (as always without music packs), the theme's fallback song is played, when the loaded sound bank is one the original plays that
//! song with ([`has_song`]). Else, and without a theme, the game's own song plays: what the game queued last, sent again
//! when the theme ends.
//!
//! **The original's songs.** In the main story (a session that is no chapter's) the moments of the original game have no
//! cues, so their theme is given by the song the game asked for last ([`original_moment`]): in a battle song 1 is `battle`,
//! song 6 `boss` and the victory song `victory`; outside one, songs 3, 4, 7, 9, 10 and 12 are `field` and song 5 is `story`.
//! A track of such a theme plays in place of the song, and only then: for a theme with no track, and for a song that has no
//! theme, the game's own music goes as it is (no fallback song, no stand-in, no track carried on from another moment).
//! Without a track for any of these five themes nothing is read or written beyond what the title does, so a run without
//! music packs is the same as it was.

use super::scene_ext::{Bus, Cpu};
use ssd_mod::Family;
use ssd_mod::music::{
    BATTLE, FIRST_PACK_GROUP, FIRST_PACK_MAP, FIRST_THEMES, MORE_SLOT, NONE, SLOT, STAND_IN,
    THEMES, TITLE,
};
use ssd_oracle::{Ctx, HostEvent};

/// `04:8514`: the sender of the queued sound commands.
pub(super) const SEND_KEY: u32 = 0x04_8514;
/// `00:9E25` and `00:A5C7`: the title routine's own `STA $2140` of its two songs (the sender does not run in it).
pub(super) const TITLE_SONG_KEYS: [u32; 2] = [0x00_9E25, 0x00_A5C7];

/// The queued music command, its repeat counter, and the sound bank.
const COMMAND: u32 = 0x7E_1306;
const REPEAT: u32 = 0x7E_1308;
const BANK: u32 = 0x7E_1303;
const GAME_MODE: u32 = 0x7E_0024;
const MAP_ID: u32 = 0x7E_01A0;
const SCENE_ID: u32 = 0x7E_01D8;
const SCENE_STATE: u32 = 0x7E_1648;
const GROUP: u32 = 0x7E_0EA3;
/// The mode of the menus' own full screens, as the party's Status page (over the field or a battle).
const MENU_PAGE: u8 = 0x03;
/// The modes after the title in which its theme goes on: the saved games ("Continue") and "Load game?".
const TITLE_MODES: [u8; 2] = [SAVED_GAMES, MENU_PAGE];
/// The command that fades the music out, and the others that leave it silent.
const FADE_OUT: u8 = 0x84;
const STOPS: [u8; 4] = [0x80, 0x81, 0x83, FADE_OUT];
/// The game's victory song: the battle's theme is over when the game asks for it.
const VICTORY_SONG: u8 = 0x02;
/// The code of the theme `victory`.
const VICTORY: u8 = 8;
/// The codes of the other themes the original's songs stand for (see [`original_moment`]).
const STORY: u8 = 2;
const FIELD: u8 = 3;
const BOSS: u8 = 5;
/// The themes of the original's songs, as bits of the host's mask: a run with a track of none of them leaves the main
/// story alone.
const ORIGINAL_THEMES: u16 =
    1 << (STORY - 1) | 1 << (FIELD - 1) | 1 << (BATTLE - 1) | 1 << (BOSS - 1) | 1 << (VICTORY - 1);
/// The original's songs of a battle (an ordinary one, and the last fight against Frieza) and of the field (the world map,
/// the town and the other maps). Song 5, the story interlude, is the theme `story`.
const BATTLE_SONG: u8 = 0x01;
const BOSS_SONG: u8 = 0x06;
const FIELD_SONGS: [u8; 6] = [0x03, 0x04, 0x07, 0x09, 0x0A, 0x0C];
const STORY_SONG: u8 = 0x05;
/// The mode of the title's saved games: its song (the town's) is no map's, so it has no theme. The songs of the map (mode 0,
/// the world map's is mode 6) and of the story's transitions (mode 7) have theirs in any other mode.
const SAVED_GAMES: u8 = 0x0E;

/// The state of the music in upper work RAM no routine of the game writes (`$7F:F9C0`, clear of the story battle's
/// bytes before it and of the host's after it): the marker, then the bytes below.
const STATE: u32 = 0x7F_F9C0;
const MARKER: [u8; 4] = *b"SSDt";
/// The theme of the last `theme` command (0: none) and the scene it was given in.
const STEP: u32 = STATE + 4;
const STEP_SCENE: u32 = STATE + 5;
/// What the sound program plays: [`GAME`], [`SILENT`], [`STOPPED`] or a fallback song.
const APPLIED: u32 = STATE + 6;
/// The song the game queued last, and whether the game stopped the music after it.
const SONG: u32 = STATE + 7;
const GAME_STOPPED: u32 = STATE + 8;
/// The bank last seen, the theme last decided, and whether the battle is won.
const SEEN_BANK: u32 = STATE + 9;
const LAST: u32 = STATE + 10;
const WON: u32 = STATE + 11;
/// The theme whose track the host is to play (0: none).
const HOST_PLAYS: u32 = STATE + 12;
/// The command queued here that may still be in the queue (0: none): the sender keeps one equal to the last it sent for
/// some frames.
const OURS: u32 = STATE + 13;
const LEN: u32 = 14;
/// [`APPLIED`]'s values beside the songs.
const GAME: u8 = 0;
const SILENT: u8 = 0xFE;
const STOPPED: u8 = 0xFD;

/// What the host writes: its marker, then the themes it has a track for (bit `code - 1`, 16 bits little endian) and the
/// complement of those two bytes. Save states and replays made before the ninth theme hold the first form: the marker
/// [`HOST_MARKER_8`], one byte of themes and its complement. It is still read.
const HOST: u32 = 0x7F_F9D0;
const HOST_MARKER: [u8; 4] = *b"SSDN";
const HOST_MARKER_8: [u8; 4] = *b"SSDM";
const HOST_LEN: usize = 8;

fn host_marked(bytes: &[u8]) -> bool {
    bytes[..4] == HOST_MARKER || bytes[..4] == HOST_MARKER_8
}

/// The host's write that says it has the tracks of `mask` (bit `code - 1` for the theme `code`), when `wram` does not say
/// so already. A run with no track writes only over what another run left (a save state made with a music pack).
#[must_use]
pub fn host_write(wram: &[u8], mask: u16) -> Option<HostEvent> {
    let mut bytes = HOST_MARKER.to_vec();
    bytes.extend(mask.to_le_bytes());
    bytes.extend((!mask).to_le_bytes());
    let at = (HOST - 0x7E_0000) as usize;
    let there = wram.get(at..at + HOST_LEN)?;
    let needed = there != &bytes[..] && (mask != 0 || host_marked(there));
    needed.then_some(HostEvent::Wram { address: HOST, bytes })
}

/// The theme whose track the host plays at this frame, as `wram` says.
#[must_use]
pub fn playing(wram: &[u8]) -> Option<u8> {
    let at = (STATE - 0x7E_0000) as usize;
    let state = wram.get(at..at + LEN as usize)?;
    let theme = state[(HOST_PLAYS - STATE) as usize];
    (state[..4] == MARKER && (1..=THEMES.len() as u8).contains(&theme)).then_some(theme)
}

fn host_mask(bus: &impl Bus) -> u16 {
    let bytes: [u8; HOST_LEN] = std::array::from_fn(|k| bus.read(HOST + k as u32));
    let [a, b, c, d] = [bytes[4], bytes[5], bytes[6], bytes[7]];
    if bytes[..4] == HOST_MARKER && a == !c && b == !d {
        u16::from_le_bytes([a, b])
    } else if bytes[..4] == HOST_MARKER_8 && a == !b {
        u16::from(a)
    } else {
        0
    }
}

/// Whether the original plays `song` with the sound bank `bank` loaded (seen in the reference replays and the map table):
/// the battles' bank is 2.
#[must_use]
fn has_song(bank: u8, song: u8) -> bool {
    match bank & 0x7F {
        0 => matches!(song, 3 | 4 | 5 | 7 | 9 | 0x0A | 0x0C),
        2 => matches!(song, 1 | 2 | 3 | 6),
        _ => false,
    }
}

/// Whether `game_mode` is one of a battle's: 2 (its start and the commands), 4 (it runs) and `$0C`, the stage some attacks
/// and power-ups run in (`docs/re/data/scenes.md`, "Modes"), after which the battle goes on.
fn in_battle(mode: u8) -> bool {
    matches!(mode & 0x7F, 2 | 4 | 0x0C)
}

/// The cues of the image.
#[derive(Debug, Clone, Copy)]
struct Item(u32);

impl Item {
    fn find(bus: &impl Bus) -> Option<Self> {
        ssd_mod::find(|address| bus.read(address), Family::Triggers, SLOT).map(Self)
    }

    /// The fallback byte of theme `code` (0: none), see `ssd_mod::music`.
    fn byte(self, bus: &impl Bus, code: u8) -> u8 {
        let index = u32::from(code - 1);
        if usize::from(code) <= FIRST_THEMES {
            return bus.read(self.0 + index);
        }
        ssd_mod::find(|address| bus.read(address), Family::Triggers, MORE_SLOT)
            .map_or(0, |more| bus.read(more + index - FIRST_THEMES as u32))
    }

    /// The theme that stands in for `code` ([`NONE`]: none), and the fallback song (0: none) of `code` or of that theme.
    fn fallback(self, bus: &impl Bus, code: u8) -> (u8, u8) {
        let byte = self.byte(bus, code);
        if byte & STAND_IN == 0 {
            return (NONE, byte);
        }
        let named = byte & !STAND_IN;
        (named, self.byte(bus, named))
    }

    /// The theme the list `list` (0 maps, 1 scenes, 2 groups) gives `key`.
    fn theme(self, bus: &impl Bus, list: u32, key: u8) -> Option<u8> {
        let mut at = self.0 + FIRST_THEMES as u32;
        for _ in 0..list {
            at += 1 + 2 * u32::from(bus.read(at));
        }
        (0..u32::from(bus.read(at)))
            .map(|i| at + 1 + 2 * i)
            .find(|&pair| bus.read(pair) == key)
            .map(|pair| bus.read(pair + 1))
    }
}

fn marked(bus: &impl Bus) -> bool {
    MARKER.iter().enumerate().all(|(k, &byte)| bus.read(STATE + k as u32) == byte)
}

/// Starts the state if it is not there: no override, the game's own music.
fn open(bus: &mut impl Bus) {
    if !marked(bus) {
        for k in 0..LEN {
            bus.write(STATE + k, MARKER.get(k as usize).copied().unwrap_or(0));
        }
        let bank = bus.read(BANK) & 0x7F;
        bus.write(SEEN_BANK, bank);
    }
}

/// The scene command `theme`: `code` is a theme, `OFF` for the game's own music, or [`NONE`] to go back to what the
/// cues give. It holds while the scene it was given in runs.
pub(super) fn step(bus: &mut impl Bus, code: u8) {
    if Item::find(bus).is_none() {
        return;
    }
    open(bus);
    let scene = bus.read(SCENE_ID);
    bus.write(STEP, code);
    bus.write(STEP_SCENE, scene);
}

/// The theme of the moment: a theme's code, `OFF` or [`NONE`].
fn moment(bus: &mut impl Bus, item: Item) -> u8 {
    let mode = bus.read(GAME_MODE) & 0x7F;
    let scene = bus.read(SCENE_ID);
    let scene_runs = bus.read(SCENE_STATE) != 0;
    // A `theme` command holds while its scene runs (a battle of the scene does not end it).
    if bus.read(STEP) != NONE && (!scene_runs || bus.read(STEP_SCENE) != scene) {
        bus.write(STEP, NONE);
    }
    let map = bus.read(MAP_ID);
    if in_battle(mode) {
        let group = bus.read(GROUP);
        let ours = i64::from(map) >= FIRST_PACK_MAP && map < 128;
        // A scene played inside the battle may have given its own (`interludes`).
        let theme = super::interludes::theme(bus).or_else(|| {
            item.theme(bus, 2, group)
                .or_else(|| (i64::from(group) >= FIRST_PACK_GROUP || ours).then_some(BATTLE))
        });
        return match theme {
            Some(_) if bus.read(WON) != 0 => VICTORY,
            Some(theme) => theme,
            None => NONE,
        };
    }
    bus.write(WON, 0);
    if scene_runs {
        let step = bus.read(STEP);
        if step != NONE {
            return step;
        }
        if let Some(theme) = item.theme(bus, 1, scene) {
            return theme;
        }
    }
    if mode == 0 {
        return item.theme(bus, 0, map).unwrap_or(NONE);
    }
    NONE
}

/// Whether the image is a chapter's session (it has the chapter's start): there the cues decide, as they always did.
fn chapter_session(bus: &impl Bus) -> bool {
    ssd_mod::find(|address| bus.read(address), Family::ChapterStart, 0).is_some()
}

/// Whether this run has left something of a track of the original's themes in the state: the host plays one, or the game's
/// music is silenced for one. What a run with no track ever started never has.
fn engaged(bus: &impl Bus) -> bool {
    marked(bus) && (bus.read(HOST_PLAYS) != NONE || bus.read(APPLIED) == SILENT)
}

/// The theme of a moment of the original game, which has no cues: what the song the game asked for last stands for (the
/// table of `docs/mods/music.md`, "The songs of the original"), or [`NONE`].
///
/// In a battle the theme is `battle` for the battle song, `boss` for the last fight's, and `victory` from the victory song
/// to the end of the battle. Outside one, on the map and in the story's transitions, the field's songs are `field` and the
/// interlude's `story`. In the title's saved games, for any other song, and from a stop or a
/// fade the game asked for (`stopped`) until its next song, there is no theme: the track ends, as the game's music does.
fn original_moment(bus: &mut impl Bus, stopped: bool) -> u8 {
    let mode = bus.read(GAME_MODE) & 0x7F;
    let song = if stopped { 0 } else { bus.read(SONG) };
    if in_battle(mode) {
        return match song {
            _ if stopped => NONE,
            _ if bus.read(WON) != 0 => VICTORY,
            BATTLE_SONG => BATTLE,
            BOSS_SONG => BOSS,
            _ => NONE,
        };
    }
    if bus.read(WON) != 0 {
        bus.write(WON, 0);
    }
    match song {
        _ if mode == SAVED_GAMES => NONE,
        STORY_SONG => STORY,
        _ if FIELD_SONGS.contains(&song) => FIELD,
        _ => NONE,
    }
}

fn queue(bus: &mut impl Bus, command: u8) {
    bus.write(COMMAND, command);
    bus.write(REPEAT, 0);
    bus.write(OURS, command);
}

/// The title is about to start one of its songs. With a track of the theme `title` the host plays it and the port gets
/// nothing (`true`); else the song goes as it is.
fn title(bus: &mut impl Bus) -> bool {
    if host_mask(bus) & (1 << (TITLE - 1)) == 0 {
        return false;
    }
    open(bus);
    bus.write(HOST_PLAYS, TITLE);
    bus.write(APPLIED, STOPPED);
    bus.write(SONG, 0);
    bus.write(GAME_STOPPED, 0);
    true
}

/// [`TITLE_SONG_KEYS`] (see [`title`]); A is the song.
pub(super) fn title_song_wrapper(ctx: &mut Ctx<'_>, key: u32) {
    if title(&mut Cpu(&mut *ctx)) {
        ctx.set_al(0);
    }
    ctx.resume_at(key);
}

/// Whether the title's track goes on at this run of the sender: it does through the saved games, whose own song is kept
/// back meanwhile. On any other screen the track is let go, never carried on to another moment, and the song kept back
/// is queued unless the game asks for something itself.
fn title_goes_on(bus: &mut impl Bus) -> bool {
    if !marked(bus) || bus.read(HOST_PLAYS) != TITLE {
        return false;
    }
    let queued = bus.read(COMMAND);
    let saved_games = TITLE_MODES.contains(&(bus.read(GAME_MODE) & 0x7F));
    if saved_games && host_mask(bus) & (1 << (TITLE - 1)) != 0 {
        if (1..0x80).contains(&queued) {
            bus.write(SONG, queued);
            bus.write(COMMAND, 0);
        }
        return true;
    }
    bus.write(HOST_PLAYS, NONE);
    let kept = bus.read(SONG);
    if queued == 0 && kept != 0 {
        queue(bus, kept);
    }
    false
}

/// One run of the sender: what the music port is to get this frame.
fn send(bus: &mut impl Bus) {
    if title_goes_on(bus) {
        return;
    }
    let item = Item::find(bus);
    let mask = host_mask(bus);
    // The main story has no cues of its own: with a track of one of the original's themes, or one still playing, its moments
    // take their theme from the song. A chapter's session never does.
    let originals = (mask & ORIGINAL_THEMES != 0 || engaged(bus)) && !chapter_session(bus);
    if item.is_none() && !originals {
        return;
    }
    open(bus);
    let queued = bus.read(COMMAND);
    // A command of ours still in the queue is not one of the game's.
    let ours = queued != 0 && queued == bus.read(OURS);
    let pending = if ours { 0 } else { queued };
    if !ours {
        bus.write(OURS, 0);
    }
    let bank = bus.read(BANK) & 0x7F;
    if bank != bus.read(SEEN_BANK) {
        // The upload of another bank stops what was playing.
        bus.write(SEEN_BANK, bank);
        bus.write(APPLIED, STOPPED);
    }
    let song = (1..0x80).contains(&pending);
    if song {
        bus.write(SONG, pending);
        bus.write(GAME_STOPPED, 0);
        if pending == VICTORY_SONG && in_battle(bus.read(GAME_MODE)) {
            bus.write(WON, 1);
        }
    }
    let has = |code: u8| (1..=THEMES.len() as u8).contains(&code) && mask & (1 << (code - 1)) != 0;
    // A menu's own screen is no moment of its own: the track that plays there goes on, whatever its theme.
    let playing = bus.read(HOST_PLAYS);
    let menu = bus.read(GAME_MODE) & 0x7F == MENU_PAGE && has(playing);
    // The cues' theme; where they give none, in the main story, the original song's.
    let (theme, derived) = if menu {
        (playing, false)
    } else {
        let cued = item.map_or(NONE, |item| moment(bus, item));
        let stopped = STOPS.contains(&pending) || bus.read(GAME_STOPPED) != 0;
        if originals && cued == NONE {
            (original_moment(bus, stopped), true)
        } else {
            (cued, false)
        }
    };
    let known = (1..=THEMES.len() as u8).contains(&theme);
    // The host's track of the theme; for a theme it has none for, the track that is playing goes on, but not into or
    // within a battle. A theme of the original's songs has its own track only: else the game's music plays.
    let held = if in_battle(bus.read(GAME_MODE)) || derived { NONE } else { bus.read(HOST_PLAYS) };
    let (stand_in, fallback) = match item {
        Some(item) if known && !derived => item.fallback(bus, theme),
        _ => (NONE, 0),
    };
    let host = [theme, stand_in, held].into_iter().find(|&t| known && has(t)).unwrap_or(NONE);
    // Between two moments of the original (a battle begins or ends) the last song is the one of the moment before, until
    // the game asks for the next: what was silenced for a track stays silent meanwhile, so that song is not heard again.
    let mode = bus.read(GAME_MODE);
    let between = originals
        && derived
        && theme == NONE
        && !song
        && mask & ORIGINAL_THEMES != 0
        && bus.read(APPLIED) == SILENT
        && mode & 0x7F != SAVED_GAMES;
    let target = if host != NONE || between {
        SILENT
    } else if fallback != 0 && has_song(bank, fallback) {
        fallback
    } else {
        GAME
    };
    if bus.read(HOST_PLAYS) != host {
        bus.write(HOST_PLAYS, host);
    }
    let changed = !menu && bus.read(LAST) != theme;
    if !menu {
        bus.write(LAST, theme);
    }
    if STOPS.contains(&pending) {
        bus.write(GAME_STOPPED, 1);
        bus.write(APPLIED, STOPPED);
        return;
    }
    if pending >= 0x80 {
        return; // another command of the sound program: it goes as it is
    }
    let applied = bus.read(APPLIED);
    if target == GAME {
        if applied != GAME {
            // The game's own music again: a song it asks for now goes as it is; else its last one, unless it stopped it. In
            // the main story the game's song is given back only after a track silenced it: what the upload of another
            // bank stopped is for the game to ask for again (the battle's song follows the encounter's sting).
            let last = bus.read(SONG);
            let given_back = !originals || applied == SILENT;
            if given_back && !song && last != 0 && bus.read(GAME_STOPPED) == 0 {
                queue(bus, last);
            }
            bus.write(APPLIED, GAME);
        }
        return;
    }
    // After a stop of the game the theme's song comes back with the game's next song, or with another theme.
    let waits = applied == STOPPED && target != SILENT && !song && !changed;
    if applied != target && !waits {
        queue(bus, if target == SILENT { FADE_OUT } else { target });
        bus.write(APPLIED, target);
    } else if song {
        queue(bus, 0); // the game's song is not heard while the theme's plays
    }
}

/// `04:8514`: the sender of the sound commands (see the module documentation); the original always runs.
pub(super) fn send_wrapper(ctx: &mut Ctx<'_>) {
    send(&mut Cpu(&mut *ctx));
    ctx.resume_at(SEND_KEY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::scene_ext::tests::Memory;
    use ssd_mod::music::{Cues, OFF, parse};

    const CUES: &str = "[fallback]\nboss = 6\ntension = 12\nrecap = 5\n\
        [[map]]\nmaps = [65]\ntheme = \"field\"\n\
        [[map]]\nmaps = [66]\ntheme = \"tension\"\n\
        [[scene]]\nscenes = [90]\ntheme = \"recap\"\n\
        [[scene]]\nscenes = [91]\ntheme = \"off\"\n\
        [[battle]]\ngroups = [123]\ntheme = \"boss\"\n";

    /// A memory that holds an image's directory with `cues` as slot [`SLOT`] of the triggers family.
    fn memory(cues: &Cues) -> Memory {
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let mut pack = ssd_mod::Pack {
            manifest: toml::from_str(&format!(
                "[pack]\nid = \"cue.pack\"\nname = \"c\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\
                 [[themes]]\nfile = \"t\"\n",
                ssd_rom::crc32(&rom)
            ))
            .unwrap(),
            files: std::collections::BTreeMap::default(),
            art: ssd_mod::LeftArt::default(),
        };
        if cues.is_empty() {
            return Memory::default();
        }
        pack.files.insert("t".into(), CUES.as_bytes().to_vec());
        built(&rom, pack)
    }

    /// A memory that holds the image of `pack` with the themes file `text`.
    fn memory_of(text: &str) -> Memory {
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let pack = ssd_mod::Pack {
            manifest: toml::from_str(&format!(
                "[pack]
id = \"cue.pack\"
name = \"c\"
version = \"1.0.0\"
game = \"{:08X}\"
                 [[themes]]
file = \"t\"
",
                ssd_rom::crc32(&rom)
            ))
            .unwrap(),
            files: [("t".to_owned(), text.as_bytes().to_vec())].into(),
            art: ssd_mod::LeftArt::default(),
        };
        built(&rom, pack)
    }

    fn built(rom: &[u8], pack: ssd_mod::Pack) -> Memory {
        built_in(rom, pack, None)
    }

    fn built_in(rom: &[u8], pack: ssd_mod::Pack, session: Option<&str>) -> Memory {
        let mut memory = Memory::default();
        let image = ssd_mod::build(rom, &[pack], session).unwrap();
        // The banks `$20` and up of the image, where the directory and the data are (LoROM).
        for (offset, &byte) in image.bytes.iter().enumerate().skip(ssd_mod::ROM_LEN) {
            let bus = ((offset / 0x8000) << 16 | 0x8000 | (offset % 0x8000)) as u32;
            memory.0.insert(bus, byte);
        }
        memory
    }

    /// The main story with the cue item of [`CUES`] (a chapter pack's fallbacks reach every session).
    fn cued_main() -> Memory {
        memory(&parse(CUES).unwrap())
    }

    /// A chapter's session with the cues of [`CUES`]: where the cues decide.
    fn cued() -> Memory {
        chaptered()
    }

    /// The session of the chapter `trial`: the image has the chapter's start, and the cues of [`CUES`].
    fn chaptered() -> Memory {
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let pack = ssd_mod::Pack {
            manifest: toml::from_str(&format!(
                "[pack]\nid = \"cue.pack\"\nname = \"c\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\
                 [[themes]]\nfile = \"t\"\n[[chapters]]\nfile = \"c\"\n",
                ssd_rom::crc32(&rom)
            ))
            .unwrap(),
            files: [
                ("t".to_owned(), CUES.as_bytes().to_vec()),
                (
                    "c".to_owned(),
                    b"[[chapter]]\nid = \"trial\"\nname = \"Test\"\nmap = 0\nleader = [1, 2]\n\
                      follower = [1, 2]\nparty = [{ character = 0, level = 1 }]\n"
                        .to_vec(),
                ),
            ]
            .into(),
            art: ssd_mod::LeftArt::default(),
        };
        built_in(&rom, pack, Some("trial"))
    }

    /// The main story as the game runs it: with no cue item (no chapter pack), and with the cue item that a chapter pack's
    /// fallbacks give every session.
    fn main_stories() -> [Memory; 2] {
        [memory(&Cues::default()), cued_main()]
    }

    /// The game queues `command` and the sender runs: what goes to the port.
    fn frame(memory: &mut Memory, command: u8) -> u8 {
        memory.write(COMMAND, command);
        send(memory);
        let sent = memory.read(COMMAND);
        memory.write(COMMAND, 0);
        sent
    }

    fn field(memory: &mut Memory, map: u8) {
        memory.write(GAME_MODE, 0);
        memory.write(MAP_ID, map);
    }

    fn mask(memory: &mut Memory, themes: &[&str]) {
        let mask =
            themes.iter().fold(0_u16, |m, t| m | 1 << (ssd_mod::music::code(t).unwrap() - 1));
        let wram = vec![0_u8; 0x2_0000];
        let Some(HostEvent::Wram { address, bytes }) = host_write(&wram, mask) else {
            panic!("a write")
        };
        for (k, byte) in bytes.into_iter().enumerate() {
            memory.write(address + k as u32, byte);
        }
    }

    fn host_plays(memory: &Memory) -> Option<u8> {
        let mut wram = vec![0_u8; 0x2_0000];
        for k in 0..LEN {
            wram[(STATE + k - 0x7E_0000) as usize] = memory.read(STATE + k);
        }
        playing(&wram)
    }

    /// `cell` (a later theme) and `boss` (a first one) stand in for `menace` and `hype`.
    const STAND_INS: &str = "[fallback]
cell = \"menace\"
menace = 12
boss = \"hype\"
hype = 5
        [[map]]
maps = [65]
theme = \"cell\"
        [[map]]
maps = [66]
theme = \"boss\"
";

    #[test]
    fn a_stand_in_plays_its_own_track_else_the_named_ones_else_the_named_ones_song() {
        let code = |name: &str| ssd_mod::music::code(name).unwrap();
        for (map, own, named, song) in [(65, "cell", "menace", 12), (66, "boss", "hype", 5)] {
            let mut memory = memory_of(STAND_INS);
            field(&mut memory, map);
            assert_eq!(frame(&mut memory, 3), song, "{own}: the named theme's song");
            let mut memory = memory_of(STAND_INS);
            mask(&mut memory, &[own, named]);
            field(&mut memory, map);
            assert_eq!(frame(&mut memory, 3), FADE_OUT);
            assert_eq!(host_plays(&memory), Some(code(own)), "its own track first");
            let mut memory = memory_of(STAND_INS);
            mask(&mut memory, &[named]);
            field(&mut memory, map);
            assert_eq!(frame(&mut memory, 3), FADE_OUT);
            assert_eq!(host_plays(&memory), Some(code(named)), "the named theme's track");
        }
    }

    #[test]
    fn without_cues_nothing_is_read_or_written() {
        let mut memory = memory(&Cues::default());
        field(&mut memory, 65);
        assert_eq!(frame(&mut memory, 3), 3);
        assert!((0..LEN).all(|k| memory.read(STATE + k) == 0));
    }

    #[test]
    fn a_chapters_session_keeps_its_cues_and_the_original_keeps_the_games_music() {
        let mut memory = chaptered();
        assert!(chapter_session(&memory));
        mask(&mut memory, &["field", "battle", "boss", "story", "victory"]);
        field(&mut memory, 5);
        assert_eq!(frame(&mut memory, 3), 3);
        assert_eq!(frame(&mut memory, 0), 0);
        memory.write(GAME_MODE, 2);
        memory.write(GROUP, 20);
        assert_eq!(frame(&mut memory, 1), 1, "an original battle");
        assert_eq!(host_plays(&memory), None);
        // Its own cues decide: a pack map has its theme, and an original song does not change it.
        field(&mut memory, 65);
        assert_eq!(frame(&mut memory, 6), FADE_OUT);
        assert_eq!(host_plays(&memory), Some(FIELD));
        memory.write(GAME_MODE, 2);
        memory.write(GROUP, 123);
        assert_eq!(frame(&mut memory, 1), 0);
        assert_eq!(host_plays(&memory), Some(BOSS));
    }

    #[test]
    fn a_theme_with_a_track_silences_the_games_song_and_gives_it_back_after() {
        let mut memory = cued();
        mask(&mut memory, &["field"]);
        field(&mut memory, 65);
        assert_eq!(frame(&mut memory, 3), FADE_OUT, "the map's song is silenced");
        assert_eq!(host_plays(&memory), Some(3));
        assert_eq!(frame(&mut memory, 0), 0, "once");
        assert_eq!(frame(&mut memory, 3), 0, "a song the game asks for again is not heard");
        field(&mut memory, 5);
        assert_eq!(frame(&mut memory, 0), 3, "the game's song is back");
        assert_eq!(host_plays(&memory), None);
    }

    #[test]
    fn without_a_track_the_fallback_plays_when_the_bank_has_it_and_a_theme_without_one_changes_nothing()
     {
        let mut memory = cued();
        field(&mut memory, 65);
        assert_eq!(frame(&mut memory, 3), 3, "`field` has no fallback");
        field(&mut memory, 66);
        assert_eq!(frame(&mut memory, 0), 12, "tension's fallback");
        assert_eq!(frame(&mut memory, 3), 0);
        assert_eq!(host_plays(&memory), None, "the host plays nothing");
        // A boss battle: the sting of the encounter goes before the battle's bank is up.
        memory.write(GAME_MODE, 2);
        memory.write(GROUP, 123);
        assert_eq!(frame(&mut memory, 0x0D), 0x0D, "bank 0 has not the boss song");
        memory.write(BANK, 0x02);
        assert_eq!(frame(&mut memory, FADE_OUT), FADE_OUT);
        assert_eq!(frame(&mut memory, 0), 0, "waits for the game's song");
        assert_eq!(frame(&mut memory, 1), 6, "the boss song in place of the battle's");
    }

    #[test]
    fn a_pack_battle_not_named_is_a_battle_and_the_victory_song_ends_it() {
        let mut memory = cued();
        mask(&mut memory, &["battle"]);
        memory.write(GAME_MODE, 2);
        memory.write(MAP_ID, 66);
        memory.write(GROUP, 20);
        assert_eq!(frame(&mut memory, 1), FADE_OUT);
        assert_eq!(host_plays(&memory), Some(BATTLE));
        memory.write(GAME_MODE, 4);
        // The theme is `victory` now and has no track: the battle's ends and the game's jingle is heard.
        assert_eq!(frame(&mut memory, VICTORY_SONG), VICTORY_SONG, "the jingle");
        assert_eq!(host_plays(&memory), None);
        field(&mut memory, 5);
        assert_eq!(frame(&mut memory, 3), 3);
        assert_eq!(frame(&mut memory, 0), 0, "an original map: the game's music goes on");
        assert_eq!(host_plays(&memory), None);
        memory.write(GAME_MODE, 2);
        memory.write(MAP_ID, 66);
        assert_eq!(frame(&mut memory, 1), FADE_OUT, "the next battle has its theme again");
    }

    #[test]
    fn the_stage_of_an_attack_is_still_the_battle() {
        let mut memory = cued();
        mask(&mut memory, &["boss", "sad"]);
        field(&mut memory, 66);
        memory.write(SCENE_STATE, 1);
        memory.write(SCENE_ID, 92);
        step(&mut memory, 7);
        memory.write(GAME_MODE, 2);
        memory.write(GROUP, 123);
        frame(&mut memory, 0);
        assert_eq!(host_plays(&memory), Some(5), "boss");
        // Some attacks and power-ups run in game mode `$0C` (bit 7 on its first frame), then the battle goes on.
        for mode in [0x8C, 0x0C, 0x84] {
            memory.write(GAME_MODE, mode);
            assert_eq!(frame(&mut memory, 1), 0, "mode {mode:02X}: the game's song is not heard");
            assert_eq!(host_plays(&memory), Some(5), "mode {mode:02X}: neither the scene's theme");
        }
        // The victory song asked for in such a stage makes the theme `victory`: with no track for it, the jingle plays.
        memory.write(GAME_MODE, 0x0C);
        assert_eq!(frame(&mut memory, VICTORY_SONG), VICTORY_SONG, "the jingle");
        assert_eq!(host_plays(&memory), None);
    }

    #[test]
    fn a_theme_without_a_track_lets_the_track_that_plays_go_on() {
        let mut memory = cued();
        mask(&mut memory, &["field", "boss"]);
        field(&mut memory, 65);
        frame(&mut memory, 3);
        assert_eq!(host_plays(&memory), Some(3));
        // A scene of a theme with a fallback song (`recap`), a command of one with none (`story`): neither is heard.
        memory.write(SCENE_STATE, 1);
        memory.write(SCENE_ID, 90);
        assert_eq!(frame(&mut memory, 0), 0, "no fallback song while music packs are on");
        assert_eq!(host_plays(&memory), Some(3));
        step(&mut memory, 2);
        assert_eq!(frame(&mut memory, 3), 0);
        assert_eq!(host_plays(&memory), Some(3));
        memory.write(SCENE_STATE, 0);
        // The game's own music (`off`, an original map) ends it: then nothing plays that could go on.
        field(&mut memory, 5);
        assert_eq!(frame(&mut memory, 0), 3, "the game's last song");
        assert_eq!(host_plays(&memory), None);
        memory.write(SCENE_STATE, 1);
        memory.write(SCENE_ID, 90);
        assert_eq!(frame(&mut memory, 0), 5, "with no track to go on, the fallback song");
        assert_eq!(host_plays(&memory), None);
    }

    #[test]
    fn a_battle_theme_without_a_track_ends_the_maps_track_for_the_games_battle_song() {
        let mut memory = cued();
        mask(&mut memory, &["field", "boss"]);
        field(&mut memory, 65);
        frame(&mut memory, 3);
        assert_eq!(host_plays(&memory), Some(3));
        memory.write(GAME_MODE, 2);
        memory.write(GROUP, 20);
        assert_eq!(frame(&mut memory, 1), 1, "the game's battle song");
        assert_eq!(host_plays(&memory), None);
        memory.write(GAME_MODE, 4);
        assert_eq!(frame(&mut memory, 0), 0);
        assert_eq!(host_plays(&memory), None);
        assert_eq!(frame(&mut memory, VICTORY_SONG), VICTORY_SONG, "the game's jingle");
        assert_eq!(host_plays(&memory), None);
        field(&mut memory, 65);
        assert_eq!(frame(&mut memory, 3), FADE_OUT, "the map's track again");
        assert_eq!(host_plays(&memory), Some(3));
    }

    #[test]
    fn the_hosts_mask_carries_the_new_themes_and_the_old_form_is_still_read() {
        let mut memory = cued();
        mask(&mut memory, &["field", "menace", "hype"]);
        assert_eq!(host_mask(&memory), 1 << 2 | 1 << 8 | 1 << 9);
        // What a save state or a replay made with eight themes holds.
        for (k, byte) in [b'S', b'S', b'D', b'M', 0x14, !0x14].into_iter().enumerate() {
            memory.write(HOST + k as u32, byte);
        }
        assert_eq!(host_mask(&memory), 0x14);
        let mut wram = vec![0_u8; 0x2_0000];
        let at = (HOST - 0x7E_0000) as usize;
        wram[at..at + 6].copy_from_slice(b"SSDM\x14\xEB");
        assert!(host_write(&wram, 0).is_some(), "the old form is taken back too");
        memory.write(SCENE_STATE, 1);
        memory.write(SCENE_ID, 90);
        mask(&mut memory, &["hype"]);
        step(&mut memory, 10);
        field(&mut memory, 5);
        frame(&mut memory, 0);
        assert_eq!(host_plays(&memory), Some(10), "the tenth theme is heard");
    }

    #[test]
    fn the_title_has_its_track_only_with_one_and_keeps_it_to_the_saved_games() {
        // With or without cues in the image: a music pack alone is enough.
        for mut memory in [cued(), memory(&Cues::default())] {
            mask(&mut memory, &["sad"]);
            assert!(!title(&mut memory), "no track: the title's own song");
            assert_eq!(host_plays(&memory), None);
            mask(&mut memory, &["sad", "title"]);
            assert!(title(&mut memory));
            assert_eq!(host_plays(&memory), Some(TITLE));
            memory.write(GAME_MODE, 0x8E);
            assert_eq!(frame(&mut memory, 4), 0, "the saved games' own song is kept back");
            assert_eq!(frame(&mut memory, 0x86), 0x86, "a command that is no song");
            memory.write(GAME_MODE, 3);
            assert_eq!(frame(&mut memory, 0), 0);
            assert_eq!(host_plays(&memory), Some(TITLE));
            field(&mut memory, 5);
            assert_eq!(frame(&mut memory, 0), 4, "the song kept back plays once the game goes on");
            assert_eq!(host_plays(&memory), None);
            // A new game: its first song ends the title's track at once.
            assert!(title(&mut memory));
            memory.write(GAME_MODE, 7);
            assert_eq!(frame(&mut memory, 2), 2);
            assert_eq!(host_plays(&memory), None);
        }
    }

    #[test]
    fn a_menu_page_keeps_the_track_that_plays_and_changes_nothing_without_one() {
        let mut memory = cued();
        mask(&mut memory, &["field"]);
        field(&mut memory, 65);
        frame(&mut memory, 3);
        // The Status page, over the field and over a battle: the game may ask for a song, which is not heard.
        for mode in [0x83, 0x03] {
            memory.write(GAME_MODE, mode);
            assert_eq!(frame(&mut memory, 0), 0);
            assert_eq!(frame(&mut memory, 3), 0);
            assert_eq!(host_plays(&memory), Some(3), "mode {mode:02X}");
        }
        field(&mut memory, 65);
        assert_eq!(frame(&mut memory, 0), 0);
        assert_eq!(host_plays(&memory), Some(3));
        // Without music packs the page is as any screen without a theme: the game's song, then the fallback again.
        let mut memory = cued();
        field(&mut memory, 66);
        assert_eq!(frame(&mut memory, 3), 12);
        memory.write(GAME_MODE, 3);
        assert_eq!(frame(&mut memory, 0), 3);
        field(&mut memory, 66);
        assert_eq!(frame(&mut memory, 0), 12);
    }

    #[test]
    fn a_track_the_host_has_no_more_does_not_go_on() {
        let mut memory = cued();
        mask(&mut memory, &["field"]);
        field(&mut memory, 65);
        frame(&mut memory, 3);
        // Other music packs now (a state loaded): the map's track is gone.
        mask(&mut memory, &["boss"]);
        assert_eq!(frame(&mut memory, 0), 3);
        assert_eq!(host_plays(&memory), None);
    }

    #[test]
    fn a_scene_has_its_theme_and_a_theme_command_overrides_it_until_the_scene_ends() {
        let mut memory = cued();
        mask(&mut memory, &["recap", "sad", "field"]);
        field(&mut memory, 65);
        frame(&mut memory, 3);
        memory.write(SCENE_STATE, 1);
        memory.write(SCENE_ID, 90);
        assert_eq!(frame(&mut memory, 0), 0, "already silent");
        assert_eq!(host_plays(&memory), Some(1), "recap");
        step(&mut memory, 7);
        frame(&mut memory, 0);
        assert_eq!(host_plays(&memory), Some(7), "sad from the step on");
        step(&mut memory, OFF);
        assert_eq!(frame(&mut memory, 0), 3, "the game's own music");
        assert_eq!(host_plays(&memory), None);
        step(&mut memory, NONE);
        frame(&mut memory, 0);
        assert_eq!(host_plays(&memory), Some(1));
        memory.write(SCENE_ID, 91);
        frame(&mut memory, 0);
        assert_eq!(host_plays(&memory), None, "a scene cued `off`");
        memory.write(SCENE_STATE, 0);
        frame(&mut memory, 0);
        assert_eq!(host_plays(&memory), Some(3), "the map's again");
    }

    #[test]
    fn a_command_of_ours_that_stays_queued_is_not_taken_for_the_games() {
        // The sender keeps a command equal to the last one it sent in the queue for some frames.
        let mut memory = cued();
        mask(&mut memory, &["field"]);
        field(&mut memory, 65);
        memory.write(COMMAND, 3);
        send(&mut memory);
        send(&mut memory);
        send(&mut memory);
        assert_eq!(memory.read(COMMAND), FADE_OUT);
        memory.write(COMMAND, 0);
        field(&mut memory, 5);
        send(&mut memory);
        assert_eq!(
            memory.read(COMMAND),
            3,
            "our fade was no stop of the game's: its song comes back"
        );
        // The same for a fallback song: it is not remembered as the game's.
        send(&mut memory);
        memory.write(COMMAND, 0);
        field(&mut memory, 66);
        send(&mut memory);
        send(&mut memory);
        memory.write(COMMAND, 0);
        field(&mut memory, 5);
        send(&mut memory);
        assert_eq!(memory.read(COMMAND), 3);
    }

    #[test]
    fn a_fade_of_the_game_is_let_through_and_a_host_write_is_made_once() {
        let mut memory = cued();
        field(&mut memory, 66);
        assert_eq!(frame(&mut memory, 3), 12);
        assert_eq!(frame(&mut memory, FADE_OUT), FADE_OUT);
        assert_eq!(frame(&mut memory, 0), 0);
        field(&mut memory, 5);
        assert_eq!(frame(&mut memory, 0), 0, "the game stopped its music: nothing to give back");
        let mut wram = vec![0_u8; 0x2_0000];
        let Some(HostEvent::Wram { address, bytes }) = host_write(&wram, 5) else { panic!() };
        let at = (address - 0x7E_0000) as usize;
        wram[at..at + bytes.len()].copy_from_slice(&bytes);
        assert_eq!(host_write(&wram, 5), None);
        assert!(host_write(&wram, 0).is_some(), "what a run with a music pack left is taken back");
        assert_eq!(
            host_write(&vec![0; 0x2_0000], 0),
            None,
            "else a run without one writes nothing"
        );
    }

    /// A bus that remembers which addresses were written (the test's own writes go to the memory itself).
    struct Watched {
        memory: Memory,
        writes: Vec<u32>,
    }

    impl Bus for Watched {
        fn read(&self, address: u32) -> u8 {
            self.memory.read(address)
        }

        fn write(&mut self, address: u32, value: u8) {
            self.writes.push(address);
            self.memory.write(address, value);
        }
    }

    #[test]
    fn the_themes_of_the_originals_songs_are_the_codes_of_their_names() {
        let code = |name| ssd_mod::music::code(name).unwrap();
        assert_eq!(
            [STORY, FIELD, BATTLE, BOSS, VICTORY],
            ["story", "field", "battle", "boss", "victory"].map(code)
        );
        assert_eq!(ORIGINAL_THEMES.count_ones(), 5);
    }

    #[test]
    fn in_the_main_story_the_battle_song_gives_way_to_a_battle_track() {
        for mut memory in main_stories() {
            mask(&mut memory, &["battle"]);
            field(&mut memory, 5);
            assert_eq!(frame(&mut memory, 3), 3, "no `field` track: the map's song");
            assert_eq!(host_plays(&memory), None);
            memory.write(GAME_MODE, 2);
            memory.write(GROUP, 20);
            assert_eq!(frame(&mut memory, 1), FADE_OUT, "the port gets no song");
            assert_eq!(host_plays(&memory), Some(BATTLE));
            memory.write(GAME_MODE, 4);
            assert_eq!(frame(&mut memory, 0), 0);
            assert_eq!(frame(&mut memory, 1), 0, "a song the game asks for again is not heard");
            assert_eq!(host_plays(&memory), Some(BATTLE));
            // The Status page keeps the track; the stage of an attack is still the battle.
            for mode in [0x83, 0x0C] {
                memory.write(GAME_MODE, mode);
                assert_eq!(frame(&mut memory, 0), 0);
                assert_eq!(host_plays(&memory), Some(BATTLE), "mode {mode:02X}");
            }
            // No track of `victory`: the game's jingle, and the battle's track ends.
            memory.write(GAME_MODE, 4);
            assert_eq!(frame(&mut memory, VICTORY_SONG), VICTORY_SONG);
            assert_eq!(host_plays(&memory), None);
            field(&mut memory, 5);
            assert_eq!(frame(&mut memory, 3), 3, "the map's song is the game's again");
        }
    }

    #[test]
    fn a_battle_without_its_track_keeps_the_games_song_and_the_last_fight_has_the_boss_track() {
        for mut memory in main_stories() {
            mask(&mut memory, &["field", "boss"]);
            memory.write(GAME_MODE, 2);
            assert_eq!(frame(&mut memory, 1), 1, "an ordinary battle, with no `battle` track");
            assert_eq!(host_plays(&memory), None);
            assert_eq!(frame(&mut memory, 0), 0);
            // The last fight against Frieza, with its own song.
            assert_eq!(frame(&mut memory, FADE_OUT), FADE_OUT);
            assert_eq!(frame(&mut memory, 6), FADE_OUT);
            assert_eq!(host_plays(&memory), Some(BOSS));
        }
        for mut memory in main_stories() {
            mask(&mut memory, &["battle"]);
            memory.write(GAME_MODE, 2);
            assert_eq!(
                frame(&mut memory, 6),
                6,
                "no `boss` track: the game's song, not `battle`'s"
            );
            assert_eq!(host_plays(&memory), None);
        }
    }

    #[test]
    fn the_victory_track_plays_from_the_victory_song_to_the_end_of_the_battle() {
        for mut memory in main_stories() {
            mask(&mut memory, &["battle", "victory"]);
            memory.write(GAME_MODE, 2);
            frame(&mut memory, 1);
            assert_eq!(host_plays(&memory), Some(BATTLE));
            memory.write(GAME_MODE, 4);
            assert_eq!(frame(&mut memory, VICTORY_SONG), 0, "the jingle is not heard");
            assert_eq!(host_plays(&memory), Some(VICTORY));
            assert_eq!(frame(&mut memory, 0), 0);
            assert_eq!(host_plays(&memory), Some(VICTORY), "until the battle ends");
            // Back on the map: the victory track ends, and the song of the battle is not heard again meanwhile.
            field(&mut memory, 5);
            assert_eq!(frame(&mut memory, 0), 0);
            assert_eq!(host_plays(&memory), None);
            assert_eq!(frame(&mut memory, 0), 0);
            assert_eq!(
                frame(&mut memory, 3),
                3,
                "then the map's song, there being no `field` track"
            );
        }
    }

    #[test]
    fn the_fields_songs_have_the_field_track_and_the_interludes_the_story_track() {
        for mut memory in main_stories() {
            mask(&mut memory, &["field", "story"]);
            for (song, theme) in
                [(3, FIELD), (4, FIELD), (7, FIELD), (9, FIELD), (0x0A, FIELD), (0x0C, FIELD)]
            {
                field(&mut memory, 5);
                frame(&mut memory, 0);
                assert_eq!(frame(&mut memory, FADE_OUT), FADE_OUT);
                frame(&mut memory, 0);
                let sent = frame(&mut memory, song);
                assert_eq!(sent, FADE_OUT, "song {song}: the game's song is silenced");
                assert_eq!(host_plays(&memory), Some(theme), "song {song}");
            }
            // The town and the map go on with one track.
            assert_eq!(frame(&mut memory, 4), 0);
            assert_eq!(host_plays(&memory), Some(FIELD));
            // The story's transition has song 5: its own track.
            memory.write(GAME_MODE, 7);
            assert_eq!(frame(&mut memory, STORY_SONG), 0, "silent already: the song is held back");
            assert_eq!(host_plays(&memory), Some(STORY));
            // A song with no theme is the game's own, and ends the track.
            field(&mut memory, 5);
            assert_eq!(frame(&mut memory, 8), 8);
            assert_eq!(host_plays(&memory), None);
        }
    }

    #[test]
    fn a_theme_without_a_track_leaves_the_games_song_and_ends_the_track_that_plays() {
        for mut memory in main_stories() {
            mask(&mut memory, &["field"]);
            field(&mut memory, 5);
            assert_eq!(frame(&mut memory, 3), FADE_OUT);
            assert_eq!(host_plays(&memory), Some(FIELD));
            // The interlude has no `story` track: its song, in place of the map's track.
            memory.write(GAME_MODE, 7);
            assert_eq!(frame(&mut memory, STORY_SONG), STORY_SONG);
            assert_eq!(host_plays(&memory), None);
        }
    }

    #[test]
    fn a_stop_of_the_game_ends_the_track_until_its_next_song() {
        for stop in [0x80, 0x81, 0x83, FADE_OUT] {
            for mut memory in main_stories() {
                mask(&mut memory, &["field"]);
                field(&mut memory, 5);
                assert_eq!(frame(&mut memory, 3), FADE_OUT);
                frame(&mut memory, 0);
                assert_eq!(frame(&mut memory, stop), stop, "the game's own command goes");
                assert_eq!(host_plays(&memory), None, "{stop:02X}");
                assert_eq!(frame(&mut memory, 0), 0, "it is not started again");
                assert_eq!(host_plays(&memory), None);
                assert_eq!(frame(&mut memory, 4), FADE_OUT, "the next song has its track");
                assert_eq!(host_plays(&memory), Some(FIELD));
            }
        }
    }

    #[test]
    fn a_battle_does_not_carry_the_maps_track_nor_play_the_maps_song_again() {
        for mut memory in main_stories() {
            mask(&mut memory, &["field", "battle"]);
            field(&mut memory, 5);
            assert_eq!(frame(&mut memory, 3), FADE_OUT);
            // The battle starts before the game asks for its song.
            memory.write(GAME_MODE, 2);
            assert_eq!(frame(&mut memory, 0), 0, "the map's song does not come back");
            assert_eq!(host_plays(&memory), None, "the map's track is not carried over");
            assert_eq!(frame(&mut memory, 1), 0, "still silent: nothing to fade");
            assert_eq!(host_plays(&memory), Some(BATTLE));
        }
    }

    #[test]
    fn the_titles_saved_games_keep_the_games_music_and_the_world_map_has_the_field_track() {
        for mut memory in main_stories() {
            mask(&mut memory, &["field", "battle", "story"]);
            memory.write(GAME_MODE, 0x8E);
            assert_eq!(frame(&mut memory, 4), 4, "the saved games' own song");
            assert_eq!(host_plays(&memory), None);
            // The world map is the game's mode 6.
            memory.write(GAME_MODE, 6);
            assert_eq!(frame(&mut memory, 3), FADE_OUT);
            assert_eq!(host_plays(&memory), Some(FIELD));
        }
    }

    #[test]
    fn after_the_encounters_sting_the_new_banks_upload_does_not_bring_the_sting_back() {
        // The sequence of the real game: the sting in the field's bank, the upload of the battle's bank, the battle's song.
        for mut memory in main_stories() {
            mask(&mut memory, &["battle"]);
            memory.write(GAME_MODE, 2);
            assert_eq!(frame(&mut memory, 0x0D), 0x0D, "the sting is the game's");
            memory.write(BANK, 2);
            assert_eq!(frame(&mut memory, 0), 0, "not asked for again");
            assert_eq!(frame(&mut memory, 0), 0);
            assert_eq!(frame(&mut memory, 1), FADE_OUT);
            assert_eq!(host_plays(&memory), Some(BATTLE));
        }
    }

    /// Every mode and song the main story may show, one after the other: what the port got each time.
    fn every_moment(bus: &mut impl Bus) -> Vec<u8> {
        let mut sent = Vec::new();
        for mode in [0, 7, 2, 4, 0x0C, 3, 0x0E, 0x0A, 0x8E] {
            for song in [3, 4, 5, 6, 0x0A, 0x84, 2, 1, 0, 0x80, 7, 9, 0x0C, 8] {
                bus.write(GAME_MODE, mode);
                bus.write(COMMAND, song);
                send(bus);
                sent.push(bus.read(COMMAND));
            }
        }
        sent
    }

    #[test]
    fn with_no_track_of_the_originals_themes_nothing_is_written_in_the_main_story() {
        // Without a cue item (no chapter pack): no write at all, with no music pack and with tracks of other themes.
        for themes in [&[][..], &["title"][..], &["recap", "tension", "sad"][..]] {
            let mut watched = Watched { memory: memory(&Cues::default()), writes: Vec::new() };
            if !themes.is_empty() {
                mask(&mut watched.memory, themes);
            }
            watched.writes.clear();
            let sent = every_moment(&mut watched);
            let games: Vec<u8> = [3, 4, 5, 6, 0x0A, 0x84, 2, 1, 0, 0x80, 7, 9, 0x0C, 8].repeat(9);
            assert_eq!(sent, games, "{themes:?}: every command goes as the game queued it");
            // The harness's own writes are the mode and the command: nothing else.
            let own = |at: &u32| *at == GAME_MODE || *at == COMMAND;
            let others: Vec<u32> = watched.writes.iter().copied().filter(|at| !own(at)).collect();
            assert!(others.is_empty(), "{themes:?}: written {others:X?}");
        }
        // With the cue item that a chapter pack's fallbacks give every session: the cues' own moments, as ever; the
        // original's songs have no theme.
        for themes in [&[][..], &["title"][..], &["recap", "tension", "sad"][..]] {
            let mut memory = cued_main();
            if !themes.is_empty() {
                mask(&mut memory, themes);
            }
            let sent = every_moment(&mut memory);
            assert_eq!(sent, [3, 4, 5, 6, 0x0A, 0x84, 2, 1, 0, 0x80, 7, 9, 0x0C, 8].repeat(9));
            assert_eq!(memory.read(LAST), NONE, "{themes:?}");
            assert_eq!(memory.read(HOST_PLAYS), NONE);
            assert_eq!(memory.read(APPLIED), GAME);
        }
    }
}
