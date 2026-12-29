//! The script of a UI snapshot (`--ui-script`): one action per line, applied in order before the
//! frame is drawn. Each line is an action the window's controls and panel make, or a target a
//! panel field takes. Blank lines and lines starting with `#` are skipped.
//!
//! ```text
//! panel open|close
//! tab routines|memory|debugger|replays
//! pause
//! step into|over|out
//! frames <n>
//! hold <buttons> <n>
//! write <address>=<hex bytes>
//! window <n> [<buttons>]
//! window key <key>
//! load <state file>
//! view 16:9|4:3|fill
//! shot <file.png>
//! dump <file>
//! select <symbol or address>
//! breakpoint <symbol or address>
//! mode <routine> original|rust|verify
//! menu open
//! menu key up|down|left|right|a|b|l|r|y|select|x
//! menu show field|menu|items|cheats|options|mods|status
//! menu battle-cheats
//! menu press <key>|esc|backspace|pad <button>
//! menu tab all|allies|tools
//! install <pack file>
//! touch menu|options|edit|hidden|play|minimal|full|stick|dpad|gamepad|nogamepad|select <group>|press <buttons>|release
//! touch pad up|down|left|right|a|b
//! touch hold select+start <ms>
//! ```
//!
//! `hold` runs `n` frames with the buttons held (`up down left right a b x y l r start select`, joined by commas) and one
//! with none, and `write` puts bytes in work RAM before the next frame, to stage a moment of the game. `load` loads a save
//! state. `window` runs `n` window frames on the window's own path (Latency Smooth, which shows a picture a frame late) with
//! the buttons held, and `window key` gives the HD menu a key whose presses the next window frames run. `view` is the
//! Aspect of the Video page. `shot` writes the picture as it is at that line, so that one run gives a film of a moment, and
//! `dump` writes the 128 KiB of work RAM. A path has no spaces.
//!
//! The `menu` lines are for `--mode enhanced`, and play the HD menu as a player does: `menu open`
//! presses A on the field, `menu key` gives the HD a key (`a` confirms, `b` cancels), and the
//! presses of the choice it starts run to their end before the next line. `menu show` checks that
//! the HD shows that screen (`field` is the command window, `menu` the Menu list, `items` the item
//! list).

use crate::debugger::StepKind;
use crate::panel::Tab;
use ssd_menus::Key;
use ssd_menus::options::controls::{self, Capture, Device};
use ssd_menus::options::video::Aspect;
use ssd_menus::view::Tab as BagTab;
use ssd_oracle::{HookMode, Joypad};
use std::fmt;

/// One action of a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Opens or closes the panel (nothing when it is so already).
    Panel { open: bool },
    /// Opens the panel on a tab.
    Tab(Tab),
    /// Pauses the game (nothing when it is paused already).
    Pause,
    /// A step of the debugger, as its button makes it (while paused).
    Step(StepKind),
    /// Runs this many frames, as a window does while it runs: a breakpoint ends them early.
    Frames(u64),
    /// Runs this many frames with the buttons held, then one with none.
    Hold(Joypad, u64),
    /// Writes bytes into work RAM at a bus address, as the host's own writes do.
    Write { address: u32, bytes: Vec<u8> },
    /// Runs this many window frames as the window does, with the buttons held.
    Window(Joypad, u64),
    /// Gives the HD menu a key, and leaves its presses to the window frames that follow.
    WindowKey(Key),
    /// Loads a save state file.
    Load(String),
    /// The Aspect row of the Video page.
    View(Aspect),
    /// Writes the picture as it is now, as the snapshot at the end is written.
    Shot(String),
    /// Writes the work RAM.
    Dump(String),
    /// Selects a symbol or an address in the Memory tab, as its "Go to" field does.
    Select(String),
    /// Adds a breakpoint at a routine or an address, as the Debugger's field does.
    Breakpoint(String),
    /// Sets the mode of one routine, as its row in the Routines tab does.
    Mode { routine: String, mode: HookMode },
    /// A line of the HD menu (Enhanced mode).
    Menu(MenuCommand),
    /// What the file picker of "Install a pack..." answers: the pack file at this path (no spaces) is installed, as the
    /// window installs it.
    Install(String),
    /// A line of the touch controls (`--touch-ui`): see [`crate::touch::Touch::script`].
    Touch(String),
}

/// What a `menu` line does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCommand {
    /// The player presses A on the field: the menu opens.
    Open,
    /// A navigation key of the HD menu.
    Key(Key),
    /// Checks that the HD shows this screen.
    Show(MenuShow),
    /// The bag's Item screen shows this tab.
    Tab(BagTab),
    /// A raw key (or, with `pad`, button) press while the Controls page waits for one.
    Press(Capture),
    /// The Cheats screen over the battle the game is in (F3, the touch MENU's Cheats).
    BattleCheats,
    /// Start: the Cards screen closes the menu.
    Close,
}

/// The HD screen a `menu show` line asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuShow {
    /// The command window of the field (or of a town).
    Field,
    /// The Menu list.
    Menu,
    /// The item list.
    Items,
    /// The cheats screen.
    Cheats,
    /// The Options screen.
    Options,
    /// The Data packs screen.
    Mods,
    /// The Status screen.
    Status,
    /// The Cards screen.
    Cards,
    /// The Text screen.
    Text,
    /// The Save screen.
    Save,
    /// The Order screen.
    Order,
}

/// A line of a script, with its number (from 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub number: usize,
    pub command: Command,
}

/// A line that is not an action of the script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ScriptError {}

/// Parses a whole script.
///
/// # Errors
///
/// The first line that is not an action, with the reason.
pub fn parse(text: &str) -> Result<Vec<Line>, ScriptError> {
    let mut lines = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let command =
            parse_command(trimmed).map_err(|message| ScriptError { line: number, message })?;
        lines.push(Line { number, command });
    }
    Ok(lines)
}

/// The action of one line, which is not blank nor a comment.
fn parse_command(text: &str) -> Result<Command, String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let Some((&action, args)) = words.split_first() else {
        return Err("empty line".to_owned());
    };
    match (action, args) {
        ("panel", ["open"]) => Ok(Command::Panel { open: true }),
        ("panel", ["close"]) => Ok(Command::Panel { open: false }),
        ("panel", _) => Err("panel takes open or close".to_owned()),
        ("tab", [name]) => tab_named(name).map(Command::Tab),
        ("tab", _) => Err("tab takes one of routines, memory, debugger, replays".to_owned()),
        ("pause", []) => Ok(Command::Pause),
        ("pause", _) => Err("pause takes no argument".to_owned()),
        ("step", [name]) => step_named(name).map(Command::Step),
        ("step", _) => Err("step takes one of into, over, out".to_owned()),
        ("frames", [count]) => count
            .parse::<u64>()
            .map(Command::Frames)
            .map_err(|_| format!("frames takes a number of frames, not `{count}`")),
        ("frames", _) => Err("frames takes one number of frames".to_owned()),
        ("hold", [buttons, count]) => {
            let pad = buttons_named(buttons)?;
            let count = count.parse().map_err(|_| HOLD_USAGE.to_owned())?;
            Ok(Command::Hold(pad, count))
        }
        ("hold", _) => Err(HOLD_USAGE.to_owned()),
        ("write", [write]) => wram_write(write),
        ("write", _) => Err(WRITE_USAGE.to_owned()),
        ("window", ["key", key]) => menu_key_named(key).map(Command::WindowKey),
        ("window", [count, rest @ ..]) if rest.len() < 2 => {
            let pad = rest.first().map_or(Ok(Joypad::default()), |names| buttons_named(names))?;
            let count = count.parse().map_err(|_| WINDOW_USAGE.to_owned())?;
            Ok(Command::Window(pad, count))
        }
        ("window", _) => Err(WINDOW_USAGE.to_owned()),
        ("load", [path]) => Ok(Command::Load((*path).to_owned())),
        ("shot", [path]) => Ok(Command::Shot((*path).to_owned())),
        ("dump", [path]) => Ok(Command::Dump((*path).to_owned())),
        ("load" | "shot" | "dump", _) => Err(format!("{action} takes the path of a file")),
        ("view", ["16:9"]) => Ok(Command::View(Aspect::Wide)),
        ("view", ["4:3"]) => Ok(Command::View(Aspect::Original)),
        ("view", ["fill"]) => Ok(Command::View(Aspect::Fill)),
        ("view", _) => Err("view takes 16:9, 4:3 or fill".to_owned()),
        ("select", [target]) => Ok(Command::Select((*target).to_owned())),
        ("breakpoint", [target]) => Ok(Command::Breakpoint((*target).to_owned())),
        ("select" | "breakpoint", _) => Err(format!("{action} takes one symbol or address")),
        ("mode", [routine, mode]) => {
            Ok(Command::Mode { routine: (*routine).to_owned(), mode: mode_named(mode)? })
        }
        ("mode", _) => Err("mode takes a routine and one of original, rust, verify".to_owned()),
        ("menu", ["open"]) => Ok(Command::Menu(MenuCommand::Open)),
        ("menu", ["battle-cheats"]) => Ok(Command::Menu(MenuCommand::BattleCheats)),
        ("menu", ["close"]) => Ok(Command::Menu(MenuCommand::Close)),
        ("menu", ["key", key]) => {
            menu_key_named(key).map(|key| Command::Menu(MenuCommand::Key(key)))
        }
        ("menu", ["show", screen]) => {
            menu_screen_named(screen).map(|screen| Command::Menu(MenuCommand::Show(screen)))
        }
        ("menu", ["tab", tab]) => {
            menu_tab_named(tab).map(|tab| Command::Menu(MenuCommand::Tab(tab)))
        }
        ("menu", ["press", "pad", name @ ..]) if !name.is_empty() => {
            menu_press_named(Device::Gamepad, &name.join(" "))
                .map(|capture| Command::Menu(MenuCommand::Press(capture)))
        }
        ("menu", ["press", name]) => menu_press_named(Device::Keyboard, name)
            .map(|capture| Command::Menu(MenuCommand::Press(capture))),
        ("menu", _) => Err(MENU_USAGE.to_owned()),
        ("install", [path]) => Ok(Command::Install((*path).to_owned())),
        ("install", _) => Err("install takes the path of a pack file".to_owned()),
        ("touch", rest) if !rest.is_empty() => Ok(Command::Touch(rest.join(" "))),
        ("touch", _) => Err("touch takes a word, such as menu, edit or press up,a".to_owned()),
        _ => Err(format!(
            "unknown action `{action}`: expected panel, tab, pause, step, frames, hold, write, window, \
             load, view, shot, dump, select, \
             breakpoint, mode, menu, install or touch"
        )),
    }
}

/// What the `hold`, `window` and `write` lines take, for the error messages.
const HOLD_USAGE: &str = "hold takes buttons and a number of frames, such as hold up,a 4";
const WINDOW_USAGE: &str =
    "window takes a number of frames and the buttons held, or key and a menu key: window 8 up";
const WRITE_USAGE: &str = "write takes a work RAM address and hex bytes, such as write 7E0734=01";

/// The joypad of a list of buttons joined by commas.
fn buttons_named(names: &str) -> Result<Joypad, String> {
    let mut pad = Joypad::default();
    for name in names.split(',') {
        *(match name {
            "up" => &mut pad.up,
            "down" => &mut pad.down,
            "left" => &mut pad.left,
            "right" => &mut pad.right,
            "a" => &mut pad.a,
            "b" => &mut pad.b,
            "x" => &mut pad.x,
            "y" => &mut pad.y,
            "l" => &mut pad.l,
            "r" => &mut pad.r,
            "start" => &mut pad.start,
            "select" => &mut pad.select,
            _ => return Err(format!("`{name}` is not a button: {HOLD_USAGE}")),
        }) = true;
    }
    Ok(pad)
}

/// The write of a `write` line: `ADDRESS=HEX`.
fn wram_write(text: &str) -> Result<Command, String> {
    let usage = || WRITE_USAGE.to_owned();
    let (address, hex) = text.split_once('=').ok_or_else(usage)?;
    let address = u32::from_str_radix(address, 16).map_err(|_| usage())?;
    if !(0x7E_0000..0x80_0000).contains(&address) || hex.is_empty() || !hex.is_ascii() {
        return Err(usage());
    }
    let bytes: Result<Vec<u8>, _> = (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(hex.get(at..at + 2).unwrap_or(""), 16))
        .collect();
    Ok(Command::Write { address, bytes: bytes.map_err(|_| usage())? })
}

/// What a `menu` line takes, for the error message.
const MENU_USAGE: &str = "menu takes open, close, key up|down|left|right|a|b|x, show field|menu|items|cheats|options|mods|cards, press <key>, or tab all|allies|tools";

fn menu_tab_named(name: &str) -> Result<BagTab, String> {
    match name {
        "all" => Ok(BagTab::All),
        "allies" => Ok(BagTab::Allies),
        "tools" => Ok(BagTab::Tools),
        _ => Err(format!("unknown tab `{name}`: expected all, allies or tools")),
    }
}

fn menu_key_named(name: &str) -> Result<Key, String> {
    match name {
        "up" => Ok(Key::Up),
        "down" => Ok(Key::Down),
        "left" => Ok(Key::Left),
        "right" => Ok(Key::Right),
        "a" => Ok(Key::Confirm),
        "b" => Ok(Key::Cancel),
        "l" => Ok(Key::TabBack),
        "r" => Ok(Key::Tab),
        "y" => Ok(Key::ResetPage),
        "select" => Ok(Key::ResetAll),
        "x" => Ok(Key::Apply),
        _ => Err(format!(
            "unknown menu key `{name}`: expected up, down, left, right, a, b, l, r, y, select or x"
        )),
    }
}

/// The press a `menu press` line gives: Esc and Backspace are the page's own, the rest a key or button by its name.
fn menu_press_named(device: Device, name: &str) -> Result<Capture, String> {
    if device == Device::Keyboard {
        match name.to_ascii_lowercase().as_str() {
            "esc" | "escape" => return Ok(Capture::Cancel),
            "backspace" => return Ok(Capture::Clear),
            _ => {}
        }
    }
    controls::code_named(device, name)
        .map(Capture::Code)
        .ok_or_else(|| format!("unknown key or button `{name}`"))
}

fn menu_screen_named(name: &str) -> Result<MenuShow, String> {
    match name {
        "field" => Ok(MenuShow::Field),
        "menu" => Ok(MenuShow::Menu),
        "items" => Ok(MenuShow::Items),
        "cheats" => Ok(MenuShow::Cheats),
        "options" => Ok(MenuShow::Options),
        "mods" => Ok(MenuShow::Mods),
        "status" => Ok(MenuShow::Status),
        "cards" => Ok(MenuShow::Cards),
        "text" => Ok(MenuShow::Text),
        "order" => Ok(MenuShow::Order),
        "save" => Ok(MenuShow::Save),
        _ => Err(format!(
            "unknown menu screen `{name}`: expected field, menu, items, cheats, options, mods, cards, text, order, status or save"
        )),
    }
}

fn tab_named(name: &str) -> Result<Tab, String> {
    match name {
        "routines" => Ok(Tab::Routines),
        "memory" => Ok(Tab::Memory),
        "debugger" => Ok(Tab::Debugger),
        "replays" => Ok(Tab::Replays),
        _ => Err(format!("unknown tab `{name}`: expected routines, memory, debugger or replays")),
    }
}

fn step_named(name: &str) -> Result<StepKind, String> {
    match name {
        "into" => Ok(StepKind::Into),
        "over" => Ok(StepKind::Over),
        "out" => Ok(StepKind::Out),
        _ => Err(format!("unknown step `{name}`: expected into, over or out")),
    }
}

fn mode_named(name: &str) -> Result<HookMode, String> {
    match name {
        "original" => Ok(HookMode::Original),
        "rust" => Ok(HookMode::Rust),
        "verify" => Ok(HookMode::Verify),
        _ => Err(format!("unknown mode `{name}`: expected original, rust or verify")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(text: &str) -> Command {
        let lines = parse(text).unwrap();
        assert_eq!(lines.len(), 1, "one action in {text:?}");
        lines[0].command.clone()
    }

    fn error(text: &str) -> ScriptError {
        parse(text).expect_err("a bad script")
    }

    #[test]
    fn a_menu_press_line_gives_a_key_a_button_or_esc_and_backspace() {
        assert_eq!(command("menu press z"), Command::Menu(MenuCommand::Press(Capture::Code(29))));
        assert_eq!(command("menu press Esc"), Command::Menu(MenuCommand::Press(Capture::Cancel)));
        assert_eq!(
            command("menu press backspace"),
            Command::Menu(MenuCommand::Press(Capture::Clear))
        );
        assert_eq!(command("menu press f5"), Command::Menu(MenuCommand::Press(Capture::Code(62))));
        assert_eq!(
            command("menu press pad D-pad Up"),
            Command::Menu(MenuCommand::Press(Capture::Code(12)))
        );
        assert!(error("menu press nonsense").message.contains("unknown key or button"));
    }

    #[test]
    fn every_action_parses_to_its_command() {
        assert_eq!(command("panel open"), Command::Panel { open: true });
        assert_eq!(command("panel close"), Command::Panel { open: false });
        assert_eq!(command("tab memory"), Command::Tab(Tab::Memory));
        assert_eq!(command("tab replays"), Command::Tab(Tab::Replays));
        assert_eq!(command("pause"), Command::Pause);
        assert_eq!(command("step over"), Command::Step(StepKind::Over));
        assert_eq!(command("frames 240"), Command::Frames(240));
        assert_eq!(command("select side_record_a"), Command::Select("side_record_a".to_owned()));
        assert_eq!(
            command("breakpoint get_active_side_record"),
            Command::Breakpoint("get_active_side_record".to_owned())
        );
        assert_eq!(
            command("mode rng_next_a verify"),
            Command::Mode { routine: "rng_next_a".to_owned(), mode: HookMode::Verify }
        );
        assert_eq!(command("menu show field"), Command::Menu(MenuCommand::Show(MenuShow::Field)));
        assert_eq!(command("menu show items"), Command::Menu(MenuCommand::Show(MenuShow::Items)));
        assert_eq!(command("menu open"), Command::Menu(MenuCommand::Open));
        assert_eq!(command("menu key a"), Command::Menu(MenuCommand::Key(Key::Confirm)));
        assert_eq!(command("menu key b"), Command::Menu(MenuCommand::Key(Key::Cancel)));
        assert_eq!(command("menu key y"), Command::Menu(MenuCommand::Key(Key::ResetPage)));
        assert_eq!(command("menu key select"), Command::Menu(MenuCommand::Key(Key::ResetAll)));
        assert_eq!(
            command("install a/story.ssdpack"),
            Command::Install("a/story.ssdpack".to_owned())
        );
        assert!(error("install").message.contains("install takes"));
        assert_eq!(command("menu key l"), Command::Menu(MenuCommand::Key(Key::TabBack)));
        assert_eq!(command("menu key r"), Command::Menu(MenuCommand::Key(Key::Tab)));
        assert_eq!(
            command("menu show options"),
            Command::Menu(MenuCommand::Show(MenuShow::Options))
        );
    }

    #[test]
    fn the_lines_that_film_a_moment_parse_to_their_commands() {
        assert_eq!(command("window 8"), Command::Window(Joypad::default(), 8));
        let up = Joypad { up: true, ..Joypad::default() };
        assert_eq!(command("window 8 up"), Command::Window(up, 8));
        assert_eq!(command("window key a"), Command::WindowKey(Key::Confirm));
        assert_eq!(command("load a/slot1.state"), Command::Load("a/slot1.state".to_owned()));
        assert_eq!(command("view 16:9"), Command::View(Aspect::Wide));
        assert_eq!(command("view 4:3"), Command::View(Aspect::Original));
        assert_eq!(command("view fill"), Command::View(Aspect::Fill));
        assert_eq!(command("shot a/one.png"), Command::Shot("a/one.png".to_owned()));
        assert_eq!(command("dump a/one.bin"), Command::Dump("a/one.bin".to_owned()));
        for bad in ["window", "window up", "window 8 z", "window 8 up a"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(error("window key w").message.contains("unknown menu key `w`"));
        assert!(error("view 21:9").message.contains("view takes 16:9, 4:3 or fill"));
        for bad in ["load", "shot", "dump", "shot a b"] {
            assert!(error(bad).message.contains("takes the path of a file"), "{bad}");
        }
    }

    #[test]
    fn a_bad_menu_line_says_what_it_takes() {
        assert!(error("menu").message.contains("menu takes open"));
        assert!(error("menu show submenu").message.contains("unknown menu screen `submenu`"));
        assert_eq!(command("menu show cheats"), Command::Menu(MenuCommand::Show(MenuShow::Cheats)));
        assert_eq!(command("menu battle-cheats"), Command::Menu(MenuCommand::BattleCheats));
        assert!(error("menu key w").message.contains("unknown menu key `w`"));
        assert_eq!(command("menu key x"), Command::Menu(MenuCommand::Key(Key::Apply)));
        assert_eq!(command("menu show mods"), Command::Menu(MenuCommand::Show(MenuShow::Mods)));
        assert_eq!(command("menu show status"), Command::Menu(MenuCommand::Show(MenuShow::Status)));
        assert_eq!(command("menu show cards"), Command::Menu(MenuCommand::Show(MenuShow::Cards)));
        assert_eq!(command("menu close"), Command::Menu(MenuCommand::Close));
        assert!(error("menu show packs").message.contains("unknown menu screen `packs`"));
    }

    #[test]
    fn spacing_is_free_and_addresses_are_kept_as_written() {
        assert_eq!(command("   tab    routines  "), Command::Tab(Tab::Routines));
        assert_eq!(command("select 7E:1400"), Command::Select("7E:1400".to_owned()));
        assert_eq!(command("breakpoint $00C0F0"), Command::Breakpoint("$00C0F0".to_owned()));
    }

    #[test]
    fn blank_lines_and_comments_are_skipped_but_counted() {
        let lines = parse("# the battle\n\n   \npanel open\n# done\ntab debugger\n").unwrap();
        let numbers: Vec<usize> = lines.iter().map(|line| line.number).collect();
        assert_eq!(numbers, [4, 6]);
        assert_eq!(lines[1].command, Command::Tab(Tab::Debugger));
        assert_eq!(parse("").unwrap(), Vec::<Line>::new());
    }

    #[test]
    fn an_unknown_action_is_an_error_on_its_line() {
        let error = error("panel open\n\nfly to the moon\n");
        assert_eq!(error.line, 3);
        assert!(error.message.contains("unknown action `fly`"), "{error}");
        assert!(error.to_string().starts_with("line 3: "), "{error}");
    }

    #[test]
    fn wrong_arguments_are_errors_that_say_what_is_expected() {
        assert!(error("panel").message.contains("open or close"));
        assert!(error("panel shut").message.contains("open or close"));
        assert!(error("tab inventory").message.contains("unknown tab `inventory`"));
        assert!(error("tab").message.contains("one of routines"));
        assert!(error("pause now").message.contains("no argument"));
        assert!(error("step sideways").message.contains("unknown step `sideways`"));
        assert!(error("step").message.contains("into, over, out"));
        assert!(error("frames many").message.contains("not `many`"));
        assert!(error("frames -3").message.contains("not `-3`"));
        assert!(error("frames 3 4").message.contains("one number"));
        assert!(error("select").message.contains("one symbol or address"));
        assert!(error("breakpoint a b").message.contains("one symbol or address"));
        assert!(error("mode rng_next_a").message.contains("routine and one of"));
        assert!(error("mode rng_next_a fast").message.contains("unknown mode `fast`"));
    }

    #[test]
    fn the_first_bad_line_is_the_one_reported() {
        let error = error("tab memory\nframes x\nfly\n");
        assert_eq!(error.line, 2);
    }

    #[test]
    fn hold_and_write_stage_a_moment() {
        let lines = parse("hold up,a 4\nwrite 7E071B=80FF\n").unwrap();
        let pad = Joypad { up: true, a: true, ..Joypad::default() };
        assert_eq!(lines[0].command, Command::Hold(pad, 4));
        assert_eq!(
            lines[1].command,
            Command::Write { address: 0x7E_071B, bytes: vec![0x80, 0xFF] }
        );
        for bad in ["hold", "hold z 4", "hold a x", "write", "write 7E0000", "write 000000=1"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
