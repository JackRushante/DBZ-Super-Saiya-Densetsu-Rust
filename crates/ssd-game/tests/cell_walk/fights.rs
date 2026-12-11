//! What the play measures of each fight (`Row`), the table it prints at its end, and the two players of a battle
//! (`Driver`): `plain`, who presses A alone, and `sensible`, who lets the game's Auto pick the cards with the Smart Auto
//! option on (the strongest move each fighter's KI pays).

use ssd_oracle::Joypad;
use std::fmt::Write as _;

/// The frames a fight may take with the sensible player and up to four fighters: past them the play fails. A round
/// takes some 3 000 frames for a fighter alone and 5 000 to 9 000 for a pair or the whole party, so the whole party,
/// and the plain player (up to [`PLAIN_ROUNDS`] rounds), get twice as many each ([`longest`]).
pub const LONGEST: u32 = 60_000;

/// The frames a fight of `fighters` may take with `driver`.
pub fn longest(driver: Driver, fighters: u32) -> u32 {
    LONGEST * if fighters > 4 { 2 } else { 1 } * if driver == Driver::Plain { 2 } else { 1 }
}

/// The end of the choice of a technique by Auto (`03:8EC7`): `Y` is the party record's offset, `$0D83` and the record's
/// `+12` the slot of the move.
pub const MOVE_CHOSEN: u32 = 0x03_8EC7;
/// The slot of the move the choice made, and the pointer of the command list it read (`$1A..$1C`).
pub const CHOSEN: u32 = 0x7E_0D83;
pub const COMMAND_LIST: u32 = 0x7E_001A;
/// The units of the party's Vegeta and Trunks in their base form, and the cards that turn them: the Super Saiyan's and
/// Super Vegeta's (`androids-tables.toml`, `cell-tables.toml`).
pub const BASE_UNITS: [u8; 2] = [80, 105];
pub const FORM_CARDS: [u8; 2] = [75, 110];

/// The jump that ends a round, and the hit step once the dodge is settled (`mods::cell`, `STUN_KEY`).
pub const ROUND_OVER: u32 = 0x05_855D;
pub const HIT_STEP: u32 = 0x05_A446;

/// The battle's state machine (`battle_phase`), its value at the end of a battle, and the result.
pub const PHASE: u32 = 0x7E_00AB;
pub const ENDING: u8 = 0x13;
pub const RESULT: u32 = 0x7E_15FA;
/// The cursors of the battle's command window (Atk., Item, Run, Menu) and of Pick and Auto under it; bit 7 asks for a
/// redraw.
pub const COMMAND_CURSOR: u32 = 0x7E_1122;
pub const PICK_CURSOR: u32 = 0x7E_1123;
/// The tile map of the battle's windows (32 words a row) and a window's top left corner; the game mode and the byte a
/// battle sets.
const TILE_MAP: u32 = 0x7E_3000;
const TOP_LEFT: u16 = 0x2832;
const GAME_MODE: u32 = 0x7E_0024;
const CONTEXT_61: u32 = 0x7E_0061;
/// The unit of the enemy in battle slot 0.
pub const ENEMY_UNIT: u32 = 0x7E_0E01;
/// `active_side`, the hit flag and the damage of the hit under way, the two side records.
pub const ACTIVE_SIDE: u32 = 0x7E_14C2;
pub const HIT_FLAG: u32 = 0x7E_14CC;
pub const DAMAGE: u32 = 0x7E_14CF;
pub const SIDE_A: u32 = 0x7E_1400;
pub const SIDE_B: u32 = 0x7E_1440;
/// The battle message on screen: a fighter who cannot move.
pub const MESSAGE: u32 = 0x7E_14E4;
pub const STUNNED: u16 = 85;

/// Who plays the battles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Driver {
    /// A hasty player: A alone, now and then, so the first card of the hand and the first move of its list.
    Plain,
    /// The game's Auto with the Smart Auto option on: each fighter takes the technique card with the largest value (else
    /// his own symbol's, else the strongest card) and, with a technique card, the strongest move his KI pays. The moves
    /// the story asks for are their fighters' strongest: Tien's Kikoho, Super Vegeta's Final Flash. Vegeta and Trunks in
    /// their base form take their form's card at the first technique card they get ([`FORM_CARDS`]).
    Sensible,
}

impl Driver {
    /// `SSD_PLAY_DRIVER=plain` or `sensible` (the default).
    pub fn from_env() -> Self {
        match std::env::var("SSD_PLAY_DRIVER").as_deref() {
            Ok("plain") => Self::Plain,
            _ => Self::Sensible,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Sensible => "sensible",
        }
    }
}

/// The player's pad, frame by frame, from what the battle's menus show.
pub struct Pad {
    driver: Driver,
    /// The frames since the last press.
    since: u32,
    /// The units that absorb ki attacks: against them the sensible player plays the blows, as the plain one.
    absorbers: Vec<u8>,
}

impl Pad {
    pub fn new(driver: Driver, absorbers: Vec<u8>) -> Self {
        Self { driver, since: 0, absorbers }
    }

    /// The pad of this frame: `frame` counts the battle's frames, `read` reads a byte of the work RAM.
    pub fn pad(&mut self, frame: u32, read: impl Fn(u32) -> u8) -> Joypad {
        let tap = Joypad { a: frame % 32 < 4, ..Joypad::default() };
        // Auto's strongest move is a ki attack, which an android of Gero's drinks: the player sees it and plays the
        // first card and its first move instead.
        if self.driver == Driver::Plain || self.absorbers.contains(&read(ENEMY_UNIT)) {
            return tap;
        }
        self.since += 1;
        let windows = Windows::of(&read);
        // Outside the command window and Pick and Auto, A moves the messages on, as the plain player's does.
        if windows == Windows::None {
            return tap;
        }
        // A press every 12 frames: the menus ignore a press within three frames of the one before, and a window takes
        // some frames to be drawn.
        if self.since < 12 {
            return Joypad::default();
        }
        self.since = 0;
        let (cursor, row) = match windows {
            Windows::Commands => (read(COMMAND_CURSOR) & 0x7F, 0),
            _ => (read(PICK_CURSOR) & 0x7F, 1),
        };
        match cursor.cmp(&row) {
            std::cmp::Ordering::Less => Joypad { down: true, ..Joypad::default() },
            std::cmp::Ordering::Greater => Joypad { up: true, ..Joypad::default() },
            std::cmp::Ordering::Equal => Joypad { a: true, ..Joypad::default() },
        }
    }
}

/// The battle's windows that the sensible player answers, read from the tile map of the windows (`menu::battle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Windows {
    None,
    /// The command window (Atk., Item, Run, Menu).
    Commands,
    /// Pick and Auto, under the command window.
    Attack,
}

impl Windows {
    fn of(read: &impl Fn(u32) -> u8) -> Self {
        let tile = |column: u32, row: u32| {
            let at = TILE_MAP + 2 * (32 * row + column);
            u16::from_le_bytes([read(at), read(at + 1)])
        };
        let battle = matches!(read(GAME_MODE) & 0x7F, 0x02 | 0x03) && read(CONTEXT_61) != 0;
        match (battle && tile(2, 19) == TOP_LEFT, tile(2, 23) == TOP_LEFT) {
            (false, _) => Self::None,
            (true, false) => Self::Commands,
            (true, true) => Self::Attack,
        }
    }
}

/// A fighter's numbers at a frame: the character, HP, KI and their maxima.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fighter {
    pub character: u8,
    pub hp: u16,
    pub ki: u16,
    pub max_hp: u16,
    pub max_ki: u16,
}

/// How a fight ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Outcome {
    /// The enemies are down.
    Won,
    /// Won by `battle.until`: the enemies at the objective's share of their HP.
    Until,
    /// Lost with the party standing: `battle.hold`'s rounds are over (or an interlude ended it).
    Held,
    /// The party is down.
    Fell,
    GameOver,
    /// The helper's limit of frames came first.
    #[default]
    Unfinished,
}

impl Outcome {
    pub fn won(self) -> bool {
        matches!(self, Self::Won | Self::Until)
    }
}

/// An action that reached the hit step.
#[derive(Debug, Clone, Copy)]
pub struct Hit {
    /// The enemy acts; the character (party) or the unit (enemy) who acts; the move's command; whether it landed; its
    /// damage.
    pub enemy: bool,
    pub who: u8,
    pub command: u8,
    pub landed: bool,
    pub damage: u32,
}

/// What a fight was, for the table.
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub name: String,
    pub group: u8,
    pub driver: Option<Driver>,
    pub rounds: u32,
    pub frames: u32,
    pub outcome: Outcome,
    pub party_start: Vec<Fighter>,
    pub party_end: Vec<Fighter>,
    pub enemy_start: u32,
    pub enemy_max: u32,
    pub enemy_end: u32,
    /// The party's actions: (character, command, how many, how many landed).
    pub moves: Vec<(u8, u8, u32, u32)>,
    /// The enemies' actions, the same way, by unit.
    pub enemy_moves: Vec<(u8, u8, u32, u32)>,
    /// HP taken from the enemies and from the party; given back to the enemies by regeneration (at a round's end) and
    /// by drains (inside a round); a change of form.
    pub dealt: u32,
    pub taken: u32,
    pub regenerated: u32,
    pub drained: u32,
    pub formed: u32,
    /// The party's turns lost to a stun; the rounds in which the party took no HP from the enemies.
    pub stunned: u32,
    pub idle_rounds: u32,
    /// The fighters who took a form during the fight (a card, or a form of their own accord): (character, unit).
    pub turned: Vec<(u8, u8)>,
}

impl Row {
    pub fn count(&mut self, hit: Hit) {
        let list = if hit.enemy { &mut self.enemy_moves } else { &mut self.moves };
        match list.iter_mut().find(|m| m.0 == hit.who && m.1 == hit.command) {
            Some(m) => {
                m.2 += 1;
                m.3 += u32::from(hit.landed);
            }
            None => list.push((hit.who, hit.command, 1, u32::from(hit.landed))),
        }
    }

    /// The table's line of this fight.
    pub fn line(&self) -> String {
        let fighters = |list: &[Fighter]| {
            list.iter()
                .map(|f| format!("{}:{}/{} ki {}/{}", f.character, f.hp, f.max_hp, f.ki, f.max_ki))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let moves = |list: &[(u8, u8, u32, u32)]| {
            list.iter()
                .map(|m| format!("{}.{}x{}({})", m.0, m.1, m.2, m.3))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let per = |n: u32| n / self.rounds.max(1);
        let mut line = format!(
            "{:<34} {:>3} {:<8} {:>3} r {:>7} f {:<9} | party {} -> {} | enemy {}/{} -> {}",
            self.name,
            self.group,
            self.driver.map_or("-", Driver::name),
            self.rounds,
            self.frames,
            format!("{:?}", self.outcome),
            fighters(&self.party_start),
            fighters(&self.party_end),
            self.enemy_start,
            self.enemy_max,
            self.enemy_end,
        );
        let _ = write!(
            line,
            " | a round: dealt {} taken {} regen {} drain {} | form {} stunned {} idle rounds {} | moves {} | enemy {}",
            per(self.dealt),
            per(self.taken),
            per(self.regenerated),
            per(self.drained),
            self.formed,
            self.stunned,
            self.idle_rounds,
            moves(&self.moves),
            moves(&self.enemy_moves),
        );
        if !self.turned.is_empty() {
            let _ = write!(line, " | turned {:?}", self.turned);
        }
        line
    }
}

/// The table of the play's fights: printed, and written to `SSD_PLAY_TABLE` when it is set.
pub fn print_table(rows: &[Row]) {
    let mut text = String::from(
        "fight                              grp driver  rounds  frames  outcome   | party (character:HP/max KI) start -> end | enemy HP start/max -> end | ...\n",
    );
    for row in rows {
        text.push_str(&row.line());
        text.push('\n');
    }
    println!("{text}");
    if let Some(path) = std::env::var_os("SSD_PLAY_TABLE") {
        std::fs::write(path, text).unwrap();
    }
}

/// The units of `pack` whose rows absorb ki attacks (`absorbs_ki`), from every table file of the pack.
pub fn absorbers(pack: &ssd_mod::Pack) -> Vec<u8> {
    let mut units = Vec::new();
    for (name, bytes) in &pack.files {
        let Some(tables) = name
            .ends_with("tables.toml")
            .then(|| std::str::from_utf8(bytes).ok()?.parse::<toml::Table>().ok())
            .flatten()
        else {
            continue;
        };
        for unit in tables.get("unit").and_then(toml::Value::as_array).into_iter().flatten() {
            if unit.get("absorbs_ki").and_then(toml::Value::as_bool) == Some(true)
                && let Some(id) = unit.get("id").and_then(toml::Value::as_integer)
            {
                units.push(id as u8);
            }
        }
    }
    units
}

/// What a story fight is for, and the bounds its rows are held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A fight the party must win: the sensible player wins it in these rounds, with a fighter above a third of his HP.
    Win(u32, u32),
    /// A trial of the Room: as [`Kind::Win`], and the plain player wins it too.
    Trial(u32, u32),
    /// A fight the story decides (a story loss, a fight held some rounds): it ends by its rule in these rounds, never
    /// won, whoever plays it.
    Story(u32, u32),
    /// The sparring in the canyon: over in these rounds, won or lost; the sensible player ends between a third and two
    /// thirds of his HP.
    Spar(u32, u32),
}

impl Kind {
    pub fn rounds(self) -> (u32, u32) {
        match self {
            Self::Win(a, b) | Self::Trial(a, b) | Self::Story(a, b) | Self::Spar(a, b) => (a, b),
        }
    }
}

/// The most rounds the plain player may take over any story fight: past them the fight is one neither side can finish.
/// He does a half to a fifth of the sensible player's damage, so a fight the sensible one wins in 6 rounds may take him
/// 30 (the Room's last trial, Vegeta against Trunks without the card, took 26 in a play of the whole chapter).
pub const PLAIN_ROUNDS: u32 = 30;

/// The bounds of the story's fights that one run can prove: only a broken fight breaks them.
pub const WIDE: (u32, u32) = (2, PLAIN_ROUNDS);

/// What the story says of a row's outcome, whatever the number of rounds: none of a finished fight's rules broken.
fn wrong_end(row: &Row, kind: Kind) -> Option<String> {
    if row.outcome == Outcome::Unfinished || row.outcome == Outcome::GameOver {
        return Some(format!("{:?}", row.outcome));
    }
    let plain = row.driver == Some(Driver::Plain);
    let fault = match kind {
        Kind::Win(..) => !plain && !row.outcome.won(),
        Kind::Trial(..) => !row.outcome.won(),
        Kind::Story(..) => row.outcome.won(),
        Kind::Spar(..) => false,
    };
    fault.then(|| format!("{:?}", row.outcome))
}

/// The rows of `rows` that break the bounds of their fight's kind (`kinds`, by the fight's name); a fight without a kind
/// is not held to any. `narrow`: the fight's own rounds and the HP left; else only [`WIDE`].
pub fn out_of_bounds(rows: &[Row], kinds: &[(&str, Kind)], narrow: bool) -> Vec<String> {
    let mut wrong = Vec::new();
    for row in rows {
        let Some(&(_, kind)) = kinds.iter().find(|(name, _)| *name == row.name) else { continue };
        let mut fault = |what: &str| {
            wrong.push(format!("{} ({}): {what}", row.name, row.driver.map_or("-", Driver::name)));
        };
        if let Some(end) = wrong_end(row, kind) {
            fault(&end);
        }
        let (min, mut max) = if narrow { kind.rounds() } else { WIDE };
        // The plain player does a half to a fifth of the sensible one's damage: a fight to be won keeps its least
        // rounds for him and ends within [`PLAIN_ROUNDS`].
        if row.driver == Some(Driver::Plain) && matches!(kind, Kind::Win(..) | Kind::Trial(..)) {
            max = max.max(PLAIN_ROUNDS);
        }
        if !(min..=max).contains(&row.rounds) {
            fault(&format!("{} rounds, not {min} to {max}", row.rounds));
        }
        if !narrow || row.driver == Some(Driver::Plain) {
            continue;
        }
        let left = |f: &Fighter| u32::from(f.hp) * 3;
        match kind {
            Kind::Win(..) | Kind::Trial(..) => {
                if !row.party_end.iter().any(|f| left(f) > u32::from(f.max_hp)) {
                    fault("nobody above a third of his HP");
                }
            }
            Kind::Spar(..) => {
                for f in &row.party_end {
                    if left(f) < u32::from(f.max_hp) || left(f) > 2 * u32::from(f.max_hp) {
                        fault(&format!("ends at {} of {} HP", f.hp, f.max_hp));
                    }
                }
            }
            Kind::Story(..) => {}
        }
    }
    wrong
}

/// The table of many runs: each fight and player with the least, the median and the most rounds, and each run's
/// outcome (its initial and the rounds) in order.
pub fn spread_table(runs: &[Vec<Row>]) -> String {
    let mut keys: Vec<(String, Driver)> = Vec::new();
    for row in runs.iter().flatten() {
        let key = (row.name.clone(), row.driver.unwrap_or(Driver::Sensible));
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let mut text = format!(
        "{:<34} {:<8} {:>3} {:>3} {:>3} | {:<8} | outcome and rounds of each run\n",
        "fight", "driver", "min", "med", "max", "HP left"
    );
    for (name, driver) in keys {
        let rows: Vec<&Row> =
            runs.iter().flatten().filter(|r| r.name == name && r.driver == Some(driver)).collect();
        let mut rounds: Vec<u32> = rows.iter().map(|r| r.rounds).collect();
        rounds.sort_unstable();
        // The best fighter's HP at the end, in percent: the least and the most of the runs.
        let hp: Vec<u32> = rows
            .iter()
            .map(|r| {
                r.party_end
                    .iter()
                    .map(|f| u32::from(f.hp) * 100 / u32::from(f.max_hp).max(1))
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        let ends = rows
            .iter()
            .map(|r| {
                let end = match r.outcome {
                    Outcome::Won => "W",
                    Outcome::Until => "U",
                    Outcome::Held => "H",
                    Outcome::Fell => "F",
                    Outcome::GameOver => "G",
                    Outcome::Unfinished => "?",
                };
                format!("{end}{}", r.rounds)
            })
            .collect::<Vec<_>>()
            .join(" ");
        let _ = writeln!(
            text,
            "{name:<34} {:<8} {:>3} {:>3} {:>3} | {:>3}-{:<3}% | {ends}",
            driver.name(),
            rounds.first().copied().unwrap_or(0),
            rounds.get(rounds.len() / 2).copied().unwrap_or(0),
            rounds.last().copied().unwrap_or(0),
            hp.iter().min().copied().unwrap_or(0),
            hp.iter().max().copied().unwrap_or(0),
        );
    }
    text
}
