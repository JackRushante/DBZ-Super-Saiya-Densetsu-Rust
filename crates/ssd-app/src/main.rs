/// The state Android keeps in the background; the desktop tests it too.
#[cfg(test)]
mod android_lifecycle;
mod app;
mod audio;
mod auto_scale;
mod backups;
mod canvas;
mod chapter;
mod debugger;
mod egui_input;
mod file_picker;
mod filter;
mod hd;
mod hd_art;
mod hd_install;
mod hook_setup;
mod hotkeys;
mod input;
mod journal;
mod lang;
mod language_pick;
mod layout;
mod loading;
mod logger;
mod music;
mod options;
mod packs;
mod panel;
mod paths;
mod perf_hint;
mod replay_io;
mod replays;
mod rom_setup;
mod saves;
mod screenshot;
#[cfg(any(target_os = "android", target_os = "linux", windows))]
mod setup;
mod setup_ui;
mod snapshot;
mod tab_debugger;
mod tab_memory;
mod tab_replays;
mod tab_routines;
#[cfg(test)]
mod test_support;
mod theme;
mod touch;
mod turbo;
mod ui;
mod ui_script;
mod video;
mod vorbis_check;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};
use hook_setup::{HookSetup, HookSwitch, HooksArg};
use ssd_game::Ruleset;
use ssd_hd::{HdOptions, Look};
use ssd_menus::options::Values;
use ssd_menus::packs::LevelsFrom;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

/// No ROM in the data directory and none given.
const EXIT_ROM_MISSING: u8 = 2;
/// The ROM is not one of the accepted images (or the cached copy is damaged).
const EXIT_ROM_REJECTED: u8 = 3;
/// The symbols file cannot be read, is invalid, or names a routine without a Rust function.
const EXIT_SYMBOLS: u8 = 4;
/// A verify run found divergences between the Rust routines and the original.
const EXIT_DIVERGENCES: u8 = 5;
/// `--install-hd-pack` named a pack that cannot be installed.
const EXIT_HD_PACK: u8 = 7;
/// The replay cannot be played or recorded as asked: unreadable, not a replay, for another ROM or
/// emulator version, an initial SRAM the cartridge does not take, or `--record` naming it.
const EXIT_REPLAY: u8 = 6;
/// A data pack cannot be read, or the set of packs is refused by its checks (`--mods`).
const EXIT_PACKS: u8 = 8;

#[derive(Parser)]
#[command(name = "ssd-recompiled", about = "Dragon Ball Z: Super Saiya Densetsu Recompiled")]
struct Cli {
    /// The last start did not reach the title screen: this run has no data packs (not an option).
    #[arg(skip)]
    safe_start: bool,
    /// Open the graphical launcher. With no page, ask only for what is still missing (on Windows, as a start with no
    /// option does).
    #[cfg(any(target_os = "linux", windows))]
    #[arg(long, value_enum, num_args = 0..=1, default_missing_value = "auto", exclusive = true)]
    setup: Option<setup::Forced>,
    /// ROM to identify, normalise and cache (needed on first launch).
    #[arg(long)]
    rom: Option<PathBuf>,
    /// Klepto v1.02 IPS patch, required with the Japanese Rev 1 ROM.
    #[arg(long, requires = "rom")]
    ips: Option<PathBuf>,
    /// Run N frames without a window, then exit (testing).
    #[arg(long)]
    headless_frames: Option<u64>,
    /// With --headless-frames: write the last frame as a BMP here.
    #[arg(long, requires = "headless_frames")]
    screenshot: Option<PathBuf>,
    /// With --headless-frames: draw the debug panel offscreen (no window) after the script's
    /// actions, and write it as a PNG here. See the README, "UI snapshots".
    #[arg(long, requires = "headless_frames", conflicts_with = "screenshot")]
    ui_snapshot: Option<PathBuf>,
    /// With --ui-snapshot: the actions to apply before the picture, one per line.
    #[arg(long, requires = "ui_snapshot")]
    ui_script: Option<PathBuf>,
    /// With --ui-snapshot: the picture's size in pixels, `WIDTHxHEIGHT` [default: 1440x900].
    #[arg(long, value_parser = parse_size, requires = "ui_snapshot")]
    ui_size: Option<(u32, u32)>,
    /// Take a ROM that is none of the known images as it is: the copier header is stripped and the
    /// game runs on it, but every part built from the canonical image (the catalogue of names and
    /// texts, the HD art, the recompiled code) is not guaranteed to line up. Also lets an HD pack
    /// made for another ROM be installed, when only the text of the ROM differs.
    #[arg(long)]
    force_rom: bool,
    /// Enhanced graphics: the picture drawn again at this many times the PPU's resolution (2 to 8),
    /// from the state the PPU drew it from. Without it the Classic picture is shown. In a window or
    /// with --ui-snapshot.
    #[arg(long, value_parser = parse_hd_scale)]
    hd_scale: Option<u32>,
    /// The HD pack folder to draw art from (made by `xtask hd-convert` and `hd-import`) [default:
    /// the newest pack of the ROM under the cache directory]. Used with --hd-scale and in the HD
    /// menus.
    #[arg(long)]
    hd_pack: Option<PathBuf>,
    /// Install this shared HD art pack (the `hd-pack.zip` file, or its folder) for your ROM before
    /// starting: the game builds its HD data from the ROM and the art, once. Without it, an
    /// `hd-pack.zip` or `hd-pack` folder next to the game is installed on the first Enhanced launch.
    #[arg(long)]
    install_hd_pack: Option<PathBuf>,
    /// Draw no HD art: the Enhanced picture is the look alone.
    #[arg(long)]
    no_hd_art: bool,
    /// Draw no HD text: the game's own letters, made bigger by the look.
    #[arg(long)]
    no_hd_font: bool,
    /// The look of the Enhanced picture: `crisp` (pixel art made bigger, the diagonals smoothed), `smooth`
    /// (bicubic) or `pixel` (no filter, whole pixels) [default: crisp]. Needs --hd-scale.
    #[arg(long, value_enum, requires = "hd_scale")]
    enhanced_look: Option<LookArg>,
    /// Which routines run in Rust: none (the original game code), all of them (rust), or all of
    /// them checked against the original code, which stays in charge (verify).
    #[arg(long, value_enum, default_value_t = HooksArg::Original)]
    hooks: HooksArg,
    /// Symbols file naming the routines to hook [default: re/symbols.toml of the workspace, else
    /// symbols.toml next to the executable].
    #[arg(long)]
    symbols: Option<PathBuf>,
    /// Where --hooks verify saves divergence reports [default: .work/divergences].
    #[arg(long)]
    divergence_dir: Option<PathBuf>,
    /// Record the session as a replay to this file: every frame's joypad from power-on and the
    /// SRAM at power-on. Needs --hooks original: a hooked call can run on past a frame with
    /// that frame's joypad, which a replay would not reproduce.
    #[arg(long)]
    record: Option<PathBuf>,
    /// Play this replay from power-on, its initial SRAM in memory (the save file is neither read
    /// nor written). A headless run stops at its end; a windowed one runs on with all buttons
    /// released. With --record, records what is played. Loading a state is disabled while
    /// recording or playing.
    #[arg(long)]
    replay: Option<PathBuf>,
    /// Run on these data packs, Enhanced mode only: each a folder with `pack.toml` or a `.ssdpack` zip,
    /// the option repeated for each pack. The set is checked against the ROM first; a pack that cannot be
    /// read or a set that is refused prints why and ends the run. A replay recorded with packs plays only
    /// with the same packs, and one recorded without them only without.
    #[arg(long, value_name = "PATH", conflicts_with = "no_mods")]
    mods: Vec<PathBuf>,
    /// Run on the ROM alone, with no data packs: the default, present so a launcher can say so.
    #[arg(long)]
    no_mods: bool,
    /// Start the chapter `ID` of the data packs (Enhanced mode only, with --mods): the game starts from the chapter's own save,
    /// in its own folder under `saves/chapters/`, and the main saves are never touched. A folder with a save already continues it.
    #[arg(long, value_name = "ID", conflicts_with = "no_mods")]
    chapter: Option<String>,
    /// With --chapter, on a chapter that has no save yet: take the party's levels, EXP and BP from slot 1 to 3 of the main
    /// game's save, or from the save of the chapter with this id (e.g. `trunks`), instead of a new start. The save is only
    /// read. A chapter with a save of its own continues it.
    #[arg(long, value_name = "SLOT|ID", requires = "chapter")]
    chapter_from: Option<LevelsFrom>,
    /// With --chapter, "Start again": the chapter's own save, if it has one, is replaced by a fresh start.
    #[arg(long, requires = "chapter")]
    chapter_again: bool,
    /// Time the window's frame loop without a window (the Enhanced picture at --hd-scale, 4 by
    /// default, and the debug panel, drawn offscreen) over these replays, each at the speeds of
    /// --bench-speeds, flat out; prints the emulated frames per second and where the time went.
    #[arg(long, num_args = 1.., value_name = "REPLAY", conflicts_with_all = ["headless_frames", "replay", "record"])]
    bench_app: Option<Vec<PathBuf>>,
    /// With --bench-app: the speeds run, comma separated [default: 1,2,4,8].
    #[arg(long, requires = "bench_app", value_delimiter = ',', default_values_t = [1_u32, 2, 4, 8])]
    bench_speeds: Vec<u32>,
    /// With --bench-app: the emulated frames timed at each speed [default: 1200].
    #[arg(long, requires = "bench_app", default_value_t = 1200)]
    bench_frames: u64,
    /// With --bench-app: the frames run before the timing starts [default: 120].
    #[arg(long, requires = "bench_app", default_value_t = 120)]
    bench_warm_up: u64,
    /// With --bench-app: draw with the debug panel closed.
    #[arg(long, requires = "bench_app")]
    bench_panel_closed: bool,
    /// With --bench-app: run exactly the speed's frames in every window frame (a steady 60 Hz clock) instead of the
    /// flat-out batches, so the percentiles are those of a window frame.
    #[arg(long, requires = "bench_app")]
    bench_lockstep: bool,
    /// With --bench-app: Latency Low (each frame's picture drawn and shown at once) instead of the default Smooth.
    #[arg(long, requires = "bench_app")]
    bench_low_latency: bool,
    /// With --bench-app: the size of the offscreen target, `WIDTHxHEIGHT` [default: 1440x900].
    #[arg(long, requires = "bench_app", value_name = "WxH", value_parser = parse_size)]
    bench_size: Option<(u32, u32)>,
    /// With --bench-app: also write the report to this file (Android has no standard output: its launch adds
    /// `bench-report.txt` in the data folder). Replays given as relative paths are also looked for in the data folder.
    #[arg(long, requires = "bench_app", value_name = "FILE")]
    bench_report: Option<PathBuf>,
    /// The rules and visuals: `classic` (the original, the reference of the replays) or `enhanced`
    /// (the HD menus in the window and in UI snapshots) [default: classic].
    #[arg(long, value_enum, default_value_t = ModeArg::Classic)]
    mode: ModeArg,
    /// Draw the touch controls (always on in the Android app): the buttons over the game, fed by touch events. With
    /// --ui-snapshot the script's `touch` lines set what they show.
    #[arg(long)]
    touch_ui: bool,
    /// The language of the game's text in Enhanced mode: `en`, or the code of a translation in the data folder
    /// (`<code>.tsv`, such as `zh-hk` for `zh-hk.tsv`, drawn with a font in its `fonts` folder) [default: the Options'
    /// choice, else English]. For this run only: the Options' choice is not changed.
    #[arg(long, value_parser = parse_lang)]
    lang: Option<ssd_menus::Language>,
}

/// `--lang`: a language's code (see `ssd_menus::Language::from_code`).
fn parse_lang(text: &str) -> Result<ssd_menus::Language, String> {
    ssd_menus::Language::from_code(text).ok_or_else(|| {
        format!("`{text}` is not a language's code: letters, digits and `-`, such as en or zh-hk")
    })
}

/// `--mode`: the two modes of the game (spec §5.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum ModeArg {
    Classic,
    Enhanced,
}

impl ModeArg {
    fn ruleset(self) -> Ruleset {
        match self {
            Self::Classic => Ruleset::classic(),
            Self::Enhanced => Ruleset::enhanced(),
        }
    }
}

pub(crate) const TITLE: &str = "Dragon Ball Z: Super Saiya Densetsu Recompiled";

fn main() -> ExitCode {
    run(std::env::args_os().collect())
}

/// The whole program for the arguments `args` (the first is the program's name). The Android library
/// (`crates/ssd-android`) calls this with the arguments it reads, since a shared library has no `argv`.
#[must_use]
pub fn run(args: Vec<std::ffi::OsString>) -> ExitCode {
    // The Android library has installed it already.
    logger::install();
    let code = run_game(args);
    logger::flush();
    code
}

fn run_game(args: Vec<std::ffi::OsString>) -> ExitCode {
    let started = std::time::Instant::now();
    let mut cli = Cli::parse_from(&args);
    #[cfg(target_os = "linux")]
    if let Some(page) = cli.setup {
        let dir = paths::data_dir();
        if let Err(error) = std::fs::create_dir_all(&dir) {
            loading::failed(true, &format!("Cannot create {}: {error}", dir.display()));
            return ExitCode::FAILURE;
        }
        logger::open_setup();
        // Said before the setup asks for a ROM: the saves matter more than the ROM to whoever has them.
        paths::set_persistent(true);
        if !say_earlier_saves(cli.lang) {
            return ExitCode::SUCCESS;
        }
        // Make the chosen mode part of the actual command line, so a later restart
        // or chapter keeps it without opening setup again.
        let mut launch = Vec::new();
        match setup::run(&mut launch, &dir, Some(page)) {
            Ok(true) => {}
            Ok(false) => return ExitCode::SUCCESS,
            Err(()) => return ExitCode::FAILURE,
        }
        if let Err(error) = packs::replace_run(&launch) {
            loading::failed(true, &format!("The game could not start: {error}"));
            return ExitCode::FAILURE;
        }
    }
    #[cfg(windows)]
    let args = match guided(args, cli.setup) {
        Ok(args) => args,
        Err(code) => return code,
    };
    #[cfg(windows)]
    if cli.setup.is_some() || args.len() > 1 {
        cli = Cli::parse_from(&args);
    }
    // A run that writes the player's files keeps its log; `SSD_LOG=1` makes any other keep it too.
    if persists(&cli) || std::env::var("SSD_LOG").is_ok_and(|v| v == "1") {
        logger::open();
    }
    log::info!("run: arguments {:?}", args.get(1..).unwrap_or_default());
    if cli.record.is_some() && cli.hooks != HooksArg::Original {
        Cli::command()
            .error(
                clap::error::ErrorKind::ArgumentConflict,
                "--record needs --hooks original: a hooked call can run on past a frame with that \
                 frame's joypad, which a replay would not reproduce",
            )
            .exit();
    }
    if !cli.mods.is_empty() && cli.mode != ModeArg::Enhanced {
        Cli::command()
            .error(
                ErrorKind::ArgumentConflict,
                "--mods needs --mode enhanced: data packs run in the Enhanced mode only",
            )
            .exit();
    }
    if cli.chapter.is_some() && cli.mode != ModeArg::Enhanced {
        Cli::command()
            .error(
                ErrorKind::ArgumentConflict,
                "--chapter needs --mode enhanced: a chapter is part of a data pack, and packs run in the Enhanced mode \
                 only",
            )
            .exit();
    }
    // Before the ROM, like the symbols: a bad script is a mistake of the command line too.
    let script = cli.ui_script.as_deref().map_or_else(Vec::new, read_script);
    // Before the ROM: a bad symbols file is a mistake of the command line, whatever the data dir.
    let hooks =
        match hook_setup::prepare(cli.hooks, cli.symbols.as_deref(), cli.divergence_dir.as_deref())
        {
            Ok(hooks) => hooks,
            Err(e) => {
                loading::failed(persists(&cli), &format!("symbols error: {e:#}"));
                return ExitCode::from(EXIT_SYMBOLS);
            }
        };
    // Only a windowed run writes the player's files (see `persists`): set before the first read.
    paths::set_persistent(persists(&cli));
    // An earlier Linux build kept its files in the launch folder. Said before the ROM is looked for: the ROM kept
    // there is not read either.
    #[cfg(target_os = "linux")]
    if persists(&cli) && !say_earlier_saves(cli.lang) {
        logger::mark(logger::Stage::Ended);
        return ExitCode::SUCCESS;
    }
    // The launchers give the mode: what may be missing is the ROM, asked for on screen.
    #[cfg(windows)]
    if persists(&cli) && cli.rom.is_none() {
        match setup::rom(&paths::data_dir()) {
            Ok(true) => {}
            Ok(false) => {
                logger::mark(logger::Stage::Ended);
                return ExitCode::SUCCESS;
            }
            Err(()) => return ExitCode::FAILURE,
        }
    }
    let rom = match rom_setup::resolve_rom(cli.rom.as_deref(), cli.ips.as_deref(), cli.force_rom) {
        Ok(rom_setup::RomSetup::Ready(bytes)) => bytes,
        Ok(rom_setup::RomSetup::Missing) => {
            let msg = "No ROM yet. Start once with:\n\nssd-recompiled --rom \"path\\to\\rom.sfc\"\n\n\
                       Accepted: Klepto v1.02 English translation, or the Japanese Rev 1 ROM with --ips dbz102.ips.";
            eprintln!("{msg}");
            if cli.headless_frames.is_none() {
                let _ = sdl3::messagebox::show_simple_message_box(
                    sdl3::messagebox::MessageBoxFlag::INFORMATION,
                    TITLE,
                    msg,
                    None,
                );
            }
            return ExitCode::from(EXIT_ROM_MISSING);
        }
        Err(e) => {
            loading::failed(persists(&cli), &format!("ROM rejected: {e:#}"));
            return ExitCode::from(EXIT_ROM_REJECTED);
        }
    };
    log::info!(
        "ROM ready: {} bytes, CRC32 {:08X}, after {:.1} s",
        rom.len(),
        ssd_rom::crc32(&rom),
        started.elapsed().as_secs_f32()
    );
    let mut session =
        match replay_io::Session::new(cli.replay.as_deref(), cli.record.as_deref(), &rom) {
            Ok(session) => session,
            Err(e) => return error_exit(persists(&cli), &e),
        };
    // No chapter until the packs start one: Android runs the game again in the same process.
    chapter::configure(None);
    logger::mark(logger::Stage::Starting);
    // Said before anything is loaded: a start that failed while loading may well fail there again.
    if persists(&cli)
        && let Some(log) = logger::take_trouble()
        && !loading::tell_trouble(&log)
    {
        logger::mark(logger::Stage::Ended);
        return ExitCode::SUCCESS;
    }
    // A start that did not reach the title may well be a data pack's doing: this one goes without them, and says so.
    if logger::take_unfinished()
        && persists(&cli)
        && cli.mode == ModeArg::Enhanced
        && cli.mods.is_empty()
        && cli.chapter.is_none()
        && !ssd_mod::set::installed(&packs::mods_dir()).is_empty()
    {
        log::warn!("the last start did not reach the title: no data packs in this one");
        cli.safe_start = true;
    }
    // The packs and the HD pack, on a thread of their own while the screen says what the start is doing.
    let cli = Arc::new(cli);
    let work = {
        let (cli, rom) = (Arc::clone(&cli), rom.clone());
        move || prepare(&cli, &rom)
    };
    let notice = |loaded: &Result<Loaded, Failure>| {
        loaded.as_ref().ok().and_then(|loaded| loaded.notice.clone())
    };
    let loaded = match loading::run(persists(&cli), work, notice) {
        Ok(Some(Ok(loaded))) => loaded,
        Ok(Some(Err(failure))) => {
            loading::failed(persists(&cli), &failure.message);
            return ExitCode::from(failure.code);
        }
        // The player closed the window while the game loaded.
        Ok(None) => {
            log::info!("the window was closed while the game loaded");
            logger::mark(logger::Stage::Ended);
            return ExitCode::SUCCESS;
        }
        Err(error) => return error_exit(persists(&cli), &error),
    };
    let image = loaded.image.as_ref().map(|image| image.bytes.clone());
    let faces = loaded.image.as_ref().map_or_else(Vec::new, |image| image.faces.clone());
    let cast = loaded.image.as_ref().map_or_else(Vec::new, |image| image.cast.clone());
    let commands = loaded.image.as_ref().map(ssd_mod::Image::commands).unwrap_or_default();
    let messages = loaded.image.as_ref().map(ssd_mod::Image::message_strings).unwrap_or_default();
    let overlays = loaded.overlays;
    // The Difficulty page's Enemy levels row: for the main story with a pack that makes the enemies follow the party (a
    // chapter keeps its own rules).
    ssd_menus::options::difficulty::offer_enemy_levels(
        chapter::id().is_none() && loaded.image.as_ref().is_some_and(scales_enemies),
    );
    // A pack of the weakest base has the player choose a number there (the boss offset of the pack is its own).
    ssd_menus::options::difficulty::offer_weakest(
        loaded.image.as_ref().and_then(ssd_mod::Image::weakest_offsets).map(|(_, boss)| boss),
    );
    session.set_packs(loaded.image);
    music::configure(loaded.music);
    lang::configure(cli.lang);
    lang::configure_session(chapter::id(), messages);
    // The chapter's fresh files: a run that persists writes them, any other keeps them in memory (see `chapter`).
    if let Err(error) = chapter::write_fresh() {
        loading::failed(persists(&cli), &format!("chapter: {error:#}"));
        return ExitCode::from(EXIT_PACKS);
    }
    touch::force(cli.touch_ui);
    // A windowed Enhanced run takes the scale and the look of the options where no flag gives them; headless
    // runs, snapshots and benchmarks ignore the saved file, so they do not depend on this PC's choices.
    let saved_video =
        cli.mode == ModeArg::Enhanced && cli.headless_frames.is_none() && cli.bench_app.is_none();
    let saved =
        if saved_video { options::read_settings().unwrap_or_default() } else { Values::new() };
    // Options > Video > HD art Off turns the art off from the next start, as `--no-hd-art` does for one run.
    hd_art::configure(hd_art::Config {
        pack: cli.hd_pack.clone(),
        off: cli.no_hd_art || !ssd_menus::options::video::hd_art_on(&saved),
        font_off: cli.no_hd_font,
        overlays,
        image,
        faces,
        cast,
        commands,
    });
    let video_start =
        options::video::start(&saved, cli.hd_scale, cli.enhanced_look.map(Look::from));
    let enhanced = if saved_video {
        Some(video_start.shown.hd())
    } else {
        cli.hd_scale.map(|scale| HdOptions {
            scale,
            look: cli.enhanced_look.map_or_else(Look::default, Look::from),
        })
    };
    if cli.hd_scale.is_some() && cli.headless_frames.is_some() && cli.ui_snapshot.is_none() {
        Cli::command()
            .error(ErrorKind::ArgumentConflict, "--hd-scale needs a window or --ui-snapshot")
            .exit()
    }
    if let Some(replays) = &cli.bench_app {
        let request = app::bench::Request {
            replays: replays.clone(),
            speeds: cli.bench_speeds.clone(),
            frames: cli.bench_frames,
            enhanced: enhanced.unwrap_or(HdOptions { scale: 4, look: Look::default() }),
            panel: !cli.bench_panel_closed,
            warm_up: cli.bench_warm_up,
            lockstep: cli.bench_lockstep,
            low_latency: cli.bench_low_latency,
            size: cli.bench_size.unwrap_or(app::bench::SIZE),
            report: cli.bench_report.clone(),
        };
        let switch = load_switch(&cli);
        return match app::bench::run(&rom, hooks.as_ref(), switch.as_ref(), &request) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => error_exit(persists(&cli), &e),
        };
    }
    let result = match (cli.headless_frames, cli.ui_snapshot.as_deref()) {
        (Some(frames), None) => {
            app::run_headless(rom, frames, cli.screenshot.as_deref(), hooks.as_ref(), session)
        }
        (Some(frames), Some(out)) => {
            let request = snapshot::Request {
                frames,
                out,
                size: cli.ui_size.unwrap_or(snapshot::DEFAULT_SIZE),
                script: &script,
                touch: cli.touch_ui,
                enhanced,
            };
            let switch = load_switch(&cli);
            app::run_ui_snapshot(
                rom,
                &request,
                hooks.as_ref(),
                switch.as_ref(),
                cli.hooks,
                cli.mode.ruleset(),
                session,
            )
        }
        (None, _) => {
            // The panel can change the hook mode of a running machine; that needs the symbols,
            // whatever mode the run starts in.
            let switch = load_switch(&cli);
            app::run_windowed(
                rom,
                hooks.as_ref(),
                cli.hooks,
                switch.as_ref(),
                cli.mode.ruleset(),
                session,
                enhanced,
                video_start,
            )
        }
    };
    let code = match result {
        Ok(stats) => {
            log::info!("the game ends after {:.0} s", started.elapsed().as_secs_f32());
            logger::mark(logger::Stage::Ended);
            ExitCode::from(finish(hooks.as_ref(), &stats))
        }
        Err(e) => error_exit(persists(&cli), &e),
    };
    // A set applied, or a chapter asked for, in the window: the game starts again now, after this run has written its files.
    if let Err(error) = packs::start_next_run() {
        log::error!("the game did not restart: {error}");
    }
    code
}

/// Windows: a start with no option, as a launcher or a double click gives, and `--setup` (`asked`) go through the setup
/// screens, in the game's own process: a launcher waits for that one. The arguments of the run (the mode chosen), or the exit
/// code of a launch that ends here.
#[cfg(windows)]
fn guided(
    args: Vec<std::ffi::OsString>,
    asked: Option<setup::Forced>,
) -> Result<Vec<std::ffi::OsString>, ExitCode> {
    let Some(page) = asked.or_else(|| (args.len() <= 1).then_some(setup::Forced::Relaunch)) else {
        return Ok(args);
    };
    paths::set_persistent(true);
    let mut launch = Vec::new();
    match setup::run(&mut launch, &paths::data_dir(), Some(page)) {
        Ok(true) => {
            packs::set_launch_args(launch.clone());
            Ok(args.into_iter().take(1).chain(launch).collect())
        }
        Ok(false) => Err(ExitCode::SUCCESS),
        Err(()) => Err(ExitCode::FAILURE),
    }
}

/// Linux: says once in a launch where the saves of an earlier version are, when this one has none (see
/// [`loading::tell_earlier_saves`]). `false` when the player closed the window.
#[cfg(target_os = "linux")]
fn say_earlier_saves(language: Option<ssd_menus::Language>) -> bool {
    if packs::restarted() {
        return true;
    }
    lang::configure(language);
    loading::tell_earlier_saves()
}

/// What the run says when it goes without packs after a start that did not finish.
const SAFE_START: &str = "The last start did not finish: the data packs are off this time.";

/// A start that cannot go on: its exit code, and what the screen and the log say.
#[derive(Debug)]
struct Failure {
    code: u8,
    message: String,
}

/// What a run loads before its first frame: the packs, the Data packs screen's list and the HD pack.
fn prepare(cli: &Cli, rom: &[u8]) -> Result<Loaded, Failure> {
    if cli.mode == ModeArg::Enhanced && persists(cli) {
        packs::clean_cache(&cli.mods);
        // Not after a start that failed: the install reads every pack, on or off.
        if !cli.safe_start {
            packs::install_all(rom);
        }
    }
    let mut loaded = load_packs(cli, rom)?;
    if let Some(id) = cli.chapter.as_deref()
        && loaded.image.is_none()
    {
        // A set of packs that is not used (see `load_packs`) has no chapter: the start is an error, not a silent start.
        let why =
            loaded.notice.as_deref().map_or_else(String::new, |notice| format!(" ({notice})"));
        return Err(Failure {
            code: EXIT_PACKS,
            message: format!("chapter: no chapter `{id}` in the data packs of this run{why}"),
        });
    }
    // The Data packs screen's list: the packs of the folder and of the run's set, with what of the set is not used.
    if cli.mode == ModeArg::Enhanced {
        let playing =
            cli.chapter.as_deref().and_then(|id| packs::chapter_name(id, &loaded.applied));
        let catalog = if cli.safe_start {
            packs::unread(loaded.notice.clone())
        } else {
            packs::build(rom, &loaded.applied, loaded.notice.clone(), playing)
        };
        packs::configure(catalog, rom);
    }
    // The HD pack of the ROM, built from the art pack beside the game when the HD picture or the HD
    // menus will draw it (Classic never does)
    let need = if cli.install_hd_pack.is_some() {
        hd_install::Need::Asked
    } else if !cli.no_hd_art
        && cli.hd_pack.is_none()
        && (cli.hd_scale.is_some() || cli.mode == ModeArg::Enhanced)
    {
        hd_install::Need::Wanted
    } else {
        hd_install::Need::No
    };
    if need != hd_install::Need::No {
        loading::step("Checking the HD pack...", None);
    }
    match hd_install::ensure(rom, need, cli.install_hd_pack.as_deref(), cli.force_rom) {
        Ok(Some(why)) => {
            let notice = loaded.notice.get_or_insert_default();
            if !notice.is_empty() {
                notice.push('\n');
            }
            notice.push_str(&why);
        }
        Ok(None) => {}
        Err(hd_install::Failed(message)) => {
            return Err(Failure { code: EXIT_HD_PACK, message: format!("HD pack: {message}") });
        }
    }
    loading::step("Starting the game...", None);
    Ok(loaded)
}

/// The data packs of this run, loaded on `rom`: the image they make (`None` without packs), the HD art of the packs to draw
/// over the installed art, the packs the run uses with their paths, and why the set the data folder enables, or a part of
/// it, is not used.
struct Loaded {
    /// The tracks of the music packs of the run.
    music: music::Library,
    image: Option<ssd_mod::Image>,
    overlays: Vec<ssd_hd::pack::Overlay>,
    applied: Vec<(PathBuf, ssd_mod::Pack)>,
    notice: Option<String>,
}

/// The packs of this run: the `--mods` packs; else, in an Enhanced run that persists, the set `mods/mods.toml` enables; else
/// none. A `--mods` set the checks refuse ends the run with the packs' exit code. Of a set from the file, a pack that is
/// not there, does not open or is refused by itself is left out and the others load; a set that is still refused is not
/// used at all. Either way the notice says which and why, on the start's screen and the Data packs screen. A `--chapter`
/// starts that chapter of the set, and the image and the HD art hold the data of its session (`ssd_mod::applies`).
fn load_packs(cli: &Cli, rom: &[u8]) -> Result<Loaded, Failure> {
    packs::configure_objects(Vec::new());
    let without = |notice| Loaded {
        music: music::Library::default(),
        image: None,
        overlays: Vec::new(),
        applied: Vec::new(),
        notice,
    };
    if cli.safe_start {
        return Ok(without(Some(SAFE_START.to_owned())));
    }
    let refused = |message: String| Failure { code: EXIT_PACKS, message };
    let from_file =
        cli.mods.is_empty() && !cli.no_mods && cli.mode == ModeArg::Enhanced && persists(cli);
    // What of the file's set is left out, one line each.
    let mut left_out = Vec::new();
    let wanted = if !cli.mods.is_empty() {
        cli.mods.clone()
    } else if from_file {
        match packs::set_found() {
            Ok((found, missing)) => {
                left_out = missing;
                found
            }
            Err(message) => return Ok(without(Some(message))),
        }
    } else {
        Vec::new()
    };
    let notice_of = |lines: &[String]| (!lines.is_empty()).then(|| lines.join("\n"));
    let session = cli.chapter.as_deref();
    let mut paths = Vec::new();
    let mut packs = Vec::new();
    let mut errors = Vec::new();
    for path in wanted {
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        packs::say_reading(&file);
        match ssd_mod::Pack::open(&path) {
            Ok(pack) => {
                packs.push(pack);
                paths.push(path);
            }
            Err(error) if from_file => {
                let why = packs::refusal_text(std::slice::from_ref(&error));
                left_out.push(format!("{file} was not loaded: {why}"));
            }
            Err(error) => errors.push(error),
        }
    }
    if errors.is_empty() && !packs.is_empty() {
        loading::step("Checking the data packs...", None);
        if let Err(mut found) = packs::check_set(rom, &paths, &packs, session) {
            if from_file {
                // The packs refused by themselves go, and the rest is checked again.
                for at in (0..packs.len()).rev() {
                    if let Some(why) = packs::own_refusal(rom, &paths[at], &packs[at]) {
                        let name = &packs[at].manifest.pack.name;
                        left_out.push(format!("{name} was not loaded: {why}"));
                        packs.remove(at);
                        paths.remove(at);
                    }
                }
                found = packs::check_set(rom, &paths, &packs, session).err().unwrap_or_default();
            }
            errors = found;
        }
    }
    if !errors.is_empty() {
        let text = packs::refusal_text(&errors);
        if from_file {
            log::warn!("the packs of mods.toml are not used: {text}");
            left_out.push(text);
            return Ok(without(notice_of(&left_out)));
        }
        for error in &errors {
            log::error!("data pack refused: {error}");
        }
        return Err(refused(format!("data pack refused: {text}")));
    }
    if packs.is_empty() {
        return Ok(without(notice_of(&left_out)));
    }
    loading::step("Building the game with the data packs...", None);
    let image = match ssd_mod::build(rom, &packs, session) {
        Ok(image) => image,
        Err(error) if from_file => {
            log::warn!("the packs of mods.toml are not used: {error}");
            left_out.push(error.to_string());
            return Ok(without(notice_of(&left_out)));
        }
        Err(error) => return Err(refused(format!("data packs: {error}"))),
    };
    for pack in &packs {
        log::info!("data pack on: {} {}", pack.manifest.pack.id, pack.manifest.pack.version);
    }
    log::info!("data packs: image built, CRC32 {:08X}", ssd_rom::crc32(&image.bytes));
    if let Some(id) = session {
        log::info!(
            "chapter: {id} starts (from {:?}, again: {})",
            cli.chapter_from,
            cli.chapter_again
        );
        let from = cli.chapter_from.as_ref();
        match chapter::start(id, &packs, rom, &image.bytes, from, cli.chapter_again) {
            Ok(session) => chapter::configure(Some(session)),
            Err(message) => return Err(refused(format!("chapter: {message}"))),
        }
    }
    let overlays = overlays_of(&paths, &packs, &image, &mut left_out);
    match ssd_mod::pack_objects(&packs, session) {
        Ok(objects) => packs::configure_objects(objects),
        Err(error) => log::warn!("the new objects of the packs have no HD labels: {error}"),
    }
    let music = music_of(&paths, &packs, &mut left_out);
    Ok(Loaded {
        music,
        image: Some(image),
        overlays,
        applied: paths.into_iter().zip(packs).collect(),
        notice: notice_of(&left_out),
    })
}

/// The HD art of each pack (`paths` are the packs, in the order of `packs`). A folder's art is read from the folder; a zip's
/// from its files unpacked once into the cache (`packs::unpacked`).
fn overlays_of(
    paths: &[PathBuf],
    packs: &[ssd_mod::Pack],
    image: &ssd_mod::Image,
    left_out: &mut Vec<String>,
) -> Vec<ssd_hd::pack::Overlay> {
    paths
        .iter()
        .zip(packs)
        .filter_map(|(path, pack)| {
            let id = pack.manifest.pack.id.as_str();
            if path.is_dir() {
                return Some(ssd_hd::pack::Overlay::of_pack(image, id, path));
            }
            let manifest = &pack.manifest;
            if manifest.map_art.is_empty()
                && manifest.face.is_empty()
                && manifest.pose_variant.is_empty()
                && manifest.map_prop.is_empty()
                && manifest.still.is_empty()
                && manifest.battle_background.is_empty()
                && image.objects.iter().all(|object| object.pack != id)
            {
                return None;
            }
            match packs::unpacked(path, pack) {
                Ok(dir) => Some(ssd_hd::pack::Overlay::of_pack(image, id, &dir)),
                Err(error) => {
                    let name = &manifest.pack.name;
                    left_out.push(format!("The HD art of {name} is not drawn: {error:#}"));
                    None
                }
            }
        })
        .collect()
}

/// The tracks of the music packs among `packs` (at `paths`): a folder's are read from the folder, a zip's from its files
/// unpacked once into the cache.
fn music_of(
    paths: &[PathBuf],
    packs: &[ssd_mod::Pack],
    left_out: &mut Vec<String>,
) -> music::Library {
    let mut folders = Vec::new();
    for (path, pack) in paths.iter().zip(packs) {
        if pack.manifest.track.is_empty() {
            continue;
        }
        if path.is_dir() {
            folders.push((path.clone(), &pack.manifest));
            continue;
        }
        match packs::unpacked(path, pack) {
            Ok(dir) => folders.push((dir, &pack.manifest)),
            Err(error) => {
                let name = &pack.manifest.pack.name;
                left_out.push(format!("The music of {name} is not played: {error:#}"));
            }
        }
    }
    music::Library::new(folders.iter().map(|(dir, manifest)| (dir.as_path(), *manifest)))
}

/// Whether this run writes the player's files (see [`paths::persists`]): a windowed run does. A headless run (a UI
/// snapshot is one), a benchmark and a replay keep their changes in memory for the run (README, "Data and files").
fn persists(cli: &Cli) -> bool {
    cli.headless_frames.is_none() && cli.replay.is_none() && cli.bench_app.is_none()
}

/// Whether the image of the run's packs makes the enemies follow the party (`enemy_scaling`).
fn scales_enemies(image: &ssd_mod::Image) -> bool {
    image.placements.iter().any(|slot| {
        slot.family == ssd_mod::Family::Feature && slot.id == ssd_mod::feature::ENEMY_SCALING
    })
}

/// `--hd-scale`: a whole scale from 2 to [`ssd_hd::MAX_SCALE`].
fn parse_hd_scale(text: &str) -> Result<u32, String> {
    text.parse::<u32>()
        .ok()
        .filter(|scale| (2..=ssd_hd::MAX_SCALE).contains(scale))
        .ok_or_else(|| format!("`{text}` is not a scale from 2 to {}", ssd_hd::MAX_SCALE))
}

/// `--enhanced-look`: the look of the Enhanced picture.
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum LookArg {
    Crisp,
    Smooth,
    Pixel,
}

impl From<LookArg> for Look {
    fn from(look: LookArg) -> Self {
        match look {
            LookArg::Crisp => Self::Crisp,
            LookArg::Smooth => Self::Smooth,
            LookArg::Pixel => Self::Pixel,
        }
    }
}

/// `--ui-size` and `--bench-size`: `WIDTHxHEIGHT` in pixels, each side from 1 to [`snapshot::MAX_SIDE`].
fn parse_size(text: &str) -> Result<(u32, u32), String> {
    let (width, height) = text
        .split_once(['x', 'X'])
        .ok_or_else(|| format!("`{text}` is not WIDTHxHEIGHT, such as 1440x900"))?;
    let side = |part: &str| {
        part.parse::<u32>()
            .ok()
            .filter(|side| (1..=snapshot::MAX_SIDE).contains(side))
            .ok_or_else(|| format!("`{text}`: each side is from 1 to {}", snapshot::MAX_SIDE))
    };
    Ok((side(width)?, side(height)?))
}

/// The script of `--ui-script`, read and checked; a bad one is a usage error (exit 2).
fn read_script(path: &Path) -> Vec<ui_script::Line> {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| script_usage_error(path, &e.to_string()));
    ui_script::parse(&text).unwrap_or_else(|e| script_usage_error(path, &e.to_string()))
}

fn script_usage_error(path: &Path, message: &str) -> ! {
    Cli::command()
        .error(ErrorKind::ValueValidation, format!("--ui-script {}: {message}", path.display()))
        .exit()
}

/// The symbols and hook switch of the panel, if the symbols file can be read: a warning says why
/// the hook mode cannot be changed otherwise.
fn load_switch(cli: &Cli) -> Option<HookSwitch> {
    HookSwitch::load(cli.symbols.as_deref(), cli.divergence_dir.as_deref())
        .inspect_err(|e| log::warn!("the hook mode cannot be changed in the panel: {e:#}"))
        .ok()
}

/// Reports a failed run: a rejected replay exits with [`EXIT_REPLAY`], anything else with 1.
fn error_exit(windowed: bool, error: &anyhow::Error) -> ExitCode {
    if replay_io::is_rejection(error) {
        loading::failed(windowed, &format!("{error:#}"));
        return ExitCode::from(EXIT_REPLAY);
    }
    loading::failed(windowed, &format!("error: {error:#}"));
    ExitCode::FAILURE
}

/// The end of a successful run, and its exit code: a verify run prints its table and fails if
/// anything diverged.
fn finish(hooks: Option<&HookSetup>, stats: &app::RunStats) -> u8 {
    let Some(hooks) = hooks.filter(|hooks| hooks.is_verify()) else {
        return 0;
    };
    println!("{}", hook_setup::stats_table(stats));
    let divergences = hook_setup::divergence_count(stats);
    if divergences == 0 {
        return 0;
    }
    let report_errors = hook_setup::report_error_count(stats);
    eprintln!(
        "{}",
        hook_setup::divergence_summary(divergences, report_errors, hooks.divergence_dir())
    );
    EXIT_DIVERGENCES
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssd_oracle::HookStats;
    use std::path::Path;

    const REPO_SYMBOLS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../re/symbols.toml");

    fn stats(divergences: u64) -> app::RunStats {
        vec![("rng_next_a".to_owned(), HookStats { calls: 9, divergences, ..HookStats::default() })]
    }

    fn setup(mode: HooksArg) -> Option<HookSetup> {
        hook_setup::prepare(mode, Some(Path::new(REPO_SYMBOLS)), None).unwrap()
    }

    #[test]
    fn the_slot_of_the_levels_goes_with_a_chapter_and_counts_from_1() {
        let cli = parse(&["--chapter", "c1", "--chapter-from", "3"]);
        assert_eq!(
            (cli.chapter.as_deref(), cli.chapter_from),
            (Some("c1"), Some(LevelsFrom::Slot(2)))
        );
        // Or the save of a chapter, by its id.
        let cli = parse(&["--chapter", "c1", "--chapter-from", "trunks"]);
        assert_eq!(cli.chapter_from, Some(LevelsFrom::Chapter("trunks".to_owned())));
        for args in [&["--chapter-from", "1"][..], &["--chapter", "c1", "--chapter-from", "0"][..]]
        {
            let all = std::iter::once("ssd-recompiled").chain(args.iter().copied());
            assert!(Cli::try_parse_from(all).is_err(), "{args:?}");
        }
    }

    #[test]
    fn only_a_verify_run_with_divergences_fails() {
        assert_eq!(finish(setup(HooksArg::Verify).as_ref(), &stats(0)), 0);
        assert_eq!(finish(setup(HooksArg::Verify).as_ref(), &stats(1)), EXIT_DIVERGENCES);
        assert_eq!(EXIT_DIVERGENCES, 5);
        // Nothing is compared outside verify, whatever the counters say.
        assert_eq!(finish(setup(HooksArg::Rust).as_ref(), &stats(1)), 0);
        assert_eq!(finish(None, &stats(1)), 0);
    }

    /// The command lines that do not persist: a headless run, a UI snapshot, a replay and a benchmark.
    const NOT_PERSISTING: [&[&str]; 4] = [
        &["--headless-frames", "600"],
        &["--headless-frames", "600", "--ui-snapshot", "panel.png"],
        &["--replay", "battle.ssdreplay"],
        &["--bench-app", "battle.ssdreplay"],
    ];

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_from(std::iter::once("ssd-recompiled").chain(args.iter().copied())).unwrap()
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn graphical_setup_is_a_separate_launch() {
        assert_eq!(parse(&[]).setup, None);
        assert_eq!(parse(&["--setup"]).setup, Some(setup::Forced::Relaunch));
        assert_eq!(parse(&["--setup", "mode"]).setup, Some(setup::Forced::Mode));
        assert_eq!(parse(&["--setup", "pack"]).setup, Some(setup::Forced::Pack));
        assert!(Cli::try_parse_from(["ssd", "--setup", "--headless-frames", "1"]).is_err());
    }

    #[test]
    fn the_windows_launcher_leaves_the_scale_to_the_options() {
        // A `--hd-scale` there wins over the Video page's Scale at every start, while the row shows the saved one.
        let launcher = include_str!("../../../tools/windows/Play Remastered.bat");
        assert!(launcher.contains("--mode enhanced"));
        assert!(!launcher.contains("--hd-scale"), "the saved scale is the one a start uses");
    }

    #[test]
    fn the_bench_options_parse() {
        let cli = parse(&[
            "--bench-app",
            "a.ssdreplay",
            "b.ssdreplay",
            "--bench-lockstep",
            "--bench-low-latency",
            "--bench-size",
            "2772x1272",
            "--bench-report",
            "report.txt",
        ]);
        assert_eq!(cli.bench_app.as_ref().map(Vec::len), Some(2));
        assert!(cli.bench_lockstep && cli.bench_low_latency);
        assert_eq!(cli.bench_size, Some((2772, 1272)));
        assert_eq!(cli.bench_report, Some(PathBuf::from("report.txt")));
        assert!(
            parse_size("0x5").is_err() && parse_size("100").is_err() && parse_size("axb").is_err()
        );
        assert!(Cli::try_parse_from(["ssd-recompiled", "--bench-lockstep"]).is_err());
    }

    #[test]
    fn the_language_is_any_code_and_english_is_en() {
        assert_eq!(parse(&[]).lang, None, "the Options' choice");
        assert_eq!(parse(&["--lang", "en"]).lang, Some(ssd_menus::Language::ENGLISH));
        assert_eq!(parse(&["--lang", "zh-hk"]).lang, Some(ssd_menus::Language::ZH_HK));
        let made_up = parse(&["--lang", "XX_YY"]).lang.unwrap();
        assert_eq!(made_up.code(), "xx-yy");
        for bad in ["", "x/y", "ui-xx"] {
            let args = ["ssd-recompiled", "--lang", bad];
            assert!(Cli::try_parse_from(args).is_err(), "{bad:?} is not a code");
        }
    }

    #[test]
    fn the_pack_options_parse_and_do_not_mix() {
        let cli = parse(&["--mode", "enhanced", "--mods", "a.ssdpack", "--mods", "pack-dir"]);
        assert_eq!(cli.mods, [PathBuf::from("a.ssdpack"), PathBuf::from("pack-dir")]);
        assert!(!cli.no_mods);
        assert!(parse(&["--no-mods"]).mods.is_empty(), "the default is the ROM alone");
        let both = ["ssd-recompiled", "--mods", "a.ssdpack", "--no-mods"];
        assert!(Cli::try_parse_from(both).is_err(), "--mods and --no-mods conflict");
    }

    #[test]
    fn a_headless_configuration_writes_no_option_file_and_a_windowed_one_does() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let file = dir.path().join("saves").join("ssd.settings");
        let mut values = Values::new();
        values.set("video.scale", 5);
        for args in NOT_PERSISTING {
            paths::set_persistent(persists(&parse(args)));
            options::write_settings(&values).unwrap();
            assert!(!file.exists(), "{args:?} wrote the PC file");
        }
        paths::set_persistent(persists(&parse(&[])));
        options::write_settings(&values).unwrap();
        assert!(file.exists(), "a windowed run writes the PC file");
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_headless_configuration_writes_no_save_file_and_a_windowed_one_does() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let saves = dir.path().join("saves");
        // What a run writes when it ends: its battery save and its bag and cheat files.
        let write_saves = |args: &[&str]| {
            paths::set_persistent(persists(&parse(args)));
            saves::battery_saves().unwrap().persist("sav", &[0x5A; 8192]).unwrap();
            saves::write_waiting().unwrap();
            hd::write_beside(&saves.join("ssd.bag"), b"bags").unwrap();
            hd::write_beside(&saves.join("ssd.cheats"), b"cheats").unwrap();
            hd::write_beside(&saves.join("ssd.mods"), b"mods").unwrap();
        };
        for args in NOT_PERSISTING {
            write_saves(args);
            assert!(!saves.exists(), "{args:?} created the saves folder");
        }
        write_saves(&[]);
        assert!(saves.join("ssd.sav").exists(), "a windowed run writes the battery save");
        assert!(saves.join("ssd.bag").exists() && saves.join("ssd.cheats").exists());
        assert!(saves.join("ssd.mods").exists());
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn the_set_the_file_enables_loads_in_a_run_that_persists_and_a_refused_one_is_not_used() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        let folder = packs::mods_dir().join("plain");
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = format!(
            "[pack]\nid = \"plain.pack\"\nname = \"Plain\"\nversion = \"1.0.0\"\ngame = \"{game}\"\n"
        );
        std::fs::write(folder.join("pack.toml"), manifest).unwrap();
        let windowed = parse(&["--mode", "enhanced"]);
        paths::set_persistent(true);
        packs::write_set(&["plain.pack".to_owned()]).unwrap();
        let Ok(loaded) = load_packs(&windowed, &rom) else { panic!("the enabled set is loaded") };
        assert_eq!(loaded.applied.len(), 1, "the pack the file enables");
        assert!(loaded.image.is_some() && loaded.notice.is_none());
        // A set the folder does not hold is not used: the run goes on without packs, and says why.
        packs::write_set(&["gone.pack".to_owned()]).unwrap();
        let Ok(loaded) = load_packs(&windowed, &rom) else { panic!("a refused file set goes on") };
        assert!(loaded.image.is_none() && loaded.applied.is_empty());
        assert_eq!(
            loaded.notice.as_deref(),
            Some("mods.toml enables `gone.pack`, which is not in the mods folder")
        );
        // A run that does not persist reads no set file, as it reads no option file.
        paths::set_persistent(false);
        let headless = parse(&["--mode", "enhanced", "--headless-frames", "1"]);
        let Ok(loaded) = load_packs(&headless, &rom) else { panic!("no packs is not a refusal") };
        assert!(loaded.image.is_none() && loaded.notice.is_none());
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_pack_that_cannot_be_loaded_is_left_out_by_name_and_the_others_load_at_every_start() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        let write = |folder: &str, id: &str, game: &str| {
            let dir = data.path().join("source").join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            let manifest = format!(
                "[pack]\nid = \"{id}\"\nname = \"{folder}\"\nversion = \"1.0.0\"\ngame = \"{game}\"\n"
            );
            std::fs::write(dir.join("pack.toml"), manifest).unwrap();
            std::fs::create_dir_all(packs::mods_dir()).unwrap();
            let zip = packs::mods_dir().join(format!("{id}.ssdpack"));
            ssd_mod::Pack::from_dir(&dir).unwrap().write_zip(&zip).unwrap();
            zip
        };
        write("Good", "good.pack", &game);
        write("Old", "old.pack", "00000001");
        // A copy cut short.
        let cut = write("Cut", "cut.pack", &game);
        let bytes = std::fs::read(&cut).unwrap();
        std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
        paths::set_persistent(true);
        let ids = ["good.pack", "old.pack", "cut.pack"].map(str::to_owned);
        packs::write_set(&ids).unwrap();
        // A battery save of an earlier session: the next start reads the same set again.
        hd::write_beside(&paths::saves_dir().join("ssd.sav"), &[0; 8192]).unwrap();
        let windowed = parse(&["--mode", "enhanced"]);
        for start in 0..2 {
            let Ok(loaded) = load_packs(&windowed, &rom) else { panic!("start {start}") };
            let applied: Vec<&str> =
                loaded.applied.iter().map(|(_, pack)| pack.manifest.pack.id.as_str()).collect();
            assert_eq!(applied, ["good.pack"], "start {start}");
            let notice = loaded.notice.expect("what was left out");
            assert!(notice.contains("cut.pack.ssdpack was not loaded"), "{notice}");
            assert!(notice.contains("Old was not loaded"), "{notice}");
        }
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_start_that_did_not_finish_loads_no_pack_and_lists_them_unread() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let folder = packs::mods_dir().join("broken");
        std::fs::create_dir_all(&folder).unwrap();
        // Its scene file is damaged: a list that opened the pack would name the file, not the pack.
        let manifest = "[pack]\nid = \"broken.pack\"\nname = \"Broken\"\nversion = \"1.0.0\"\ngame = \"0\"\n\
                        [[scene]]\nid = 82\nfile = \"a\"\n";
        std::fs::write(folder.join("pack.toml"), manifest).unwrap();
        std::fs::write(folder.join("a"), "not a scene").unwrap();
        paths::set_persistent(true);
        packs::write_set(&["broken.pack".to_owned()]).unwrap();
        let mut cli = parse(&["--mode", "enhanced"]);
        cli.safe_start = true;
        let Ok(loaded) = load_packs(&cli, &[]) else { panic!("the game starts") };
        assert!(loaded.image.is_none() && loaded.applied.is_empty());
        assert_eq!(loaded.notice.as_deref(), Some(SAFE_START));
        let catalog = packs::unread(loaded.notice.clone());
        assert_eq!((catalog.packs[0].name.as_str(), catalog.packs[0].on), ("Broken", false));
        assert_eq!(packs::read_set().unwrap(), ["broken.pack"], "the set stays for the next start");
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }
}
