use crate::canvas::GameView;
use crate::debugger::{self, Banner, StepKind};
use crate::egui_input::InputAdapter;
use crate::filter;
use crate::hd::{self, Hd};
use crate::hd_art;
use crate::hook_setup::{DEFAULT_DIVERGENCE_DIR, HookSetup, HookSwitch, HooksArg};
use crate::hotkeys::{self, Speed};
use crate::input::InputState;
use crate::music;

use crate::options::audio::AudioSettings;

use crate::options::controls::{self as bindings, Bindings};

use crate::auto_scale::{AutoScale, WindowFrame};
use crate::options::video::{Start, VideoSettings};
use crate::packs;
use crate::panel::{
    Controls, DebugAction, DivergenceWatch, Effect, FpsCounter, HooksSwitch, KeyRoute, PanelAction,
    PanelState, ReplayAction, Tab, route_key,
};
use crate::replay_io::Session;
use crate::replays::{self, Outcome, REPLAYS_DIR, Verification};
use crate::screenshot;
use crate::snapshot;
use crate::tab_memory;
use crate::tab_routines::{self, FrameHistory};
use crate::touch::{self, Touch};
use crate::ui::{self, Status, View};
use crate::ui_script::{Command, Line, MenuCommand, MenuShow};
use crate::{audio, paths, saves, video};
use anyhow::Context;
use sdl3::event::{Event, WindowEvent};
use sdl3::gamepad::Gamepad;
use sdl3::keyboard::Scancode;
use ssd_game::Ruleset;
use ssd_game::menu::driver::Curtain;
use ssd_hd::world::WideFrame;
use ssd_hd::{HdFrame, HdOptions, png};
use ssd_menus::Screen;
use ssd_menus::options::Values;
use ssd_menus::options::video::Aspect;
use ssd_oracle::report::ReproHeader;
use ssd_oracle::{
    AudioSink, CORE_VERSION, Frame, FrameSize, HookAction, HookMode, HookStats, HostEvent, Joypad,
    LockstepRun, LockstepStep, MODE_ENHANCED, Machine, NullAudio, Replay, StepOptions, Stopped,
    Stops, Symbols, repro,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub mod bench;

/// The dispatch counters of a run's hooked routines, in table order (empty without hooks).
pub type RunStats = Vec<(String, HookStats)>;

/// Verification work per window frame: the run goes on this long, then the frame is drawn.
const VERIFY_SLICE: Duration = Duration::from_millis(10);
/// Frames of an HD menu choice run per window frame while the choice runs (the curtain is up, so
/// the picture waits for it): a choice takes a few hundred frames.
const HD_BURST: u32 = 64;

/// The machine of a run at power-on (the replay's when `session` plays one, else with the battery
/// save of the saves folder, see [`saves::battery_saves`]), hooks installed.
fn new_machine(
    rom: Vec<u8>,
    hooks: Option<&HookSetup>,
    session: &mut Session,
) -> anyhow::Result<Machine> {
    let mut machine = session.power_on(rom, saves::battery_saves)?;
    if let Some(hooks) = hooks {
        hooks.install(&mut machine);
    }
    Ok(machine)
}

/// A machine at power-on for `session` (its replay's, or with the save files), with the hook mode
/// `mode` installed when there is a symbols file to take its table from.
fn fresh_machine(
    rom: &[u8],
    session: &mut Session,
    mode: HooksArg,
    switch: Option<&HookSwitch>,
) -> anyhow::Result<Machine> {
    let mut machine = session.power_on(rom.to_vec(), saves::battery_saves)?;
    if let Some(switch) = switch.filter(|_| mode != HooksArg::Original) {
        switch.apply(&mut machine, mode)?;
    }
    Ok(machine)
}

/// The battery save of `machine` as it is now goes to its file: the core only hands it over every 30 frames.
fn flush_saves(machine: &mut Machine) -> anyhow::Result<()> {
    machine.flush_saves()?;
    saves::write_waiting()
}

/// Ends a run: SRAM is flushed whether the run succeeded or not, since the core only writes it
/// every 30 frames and the last half second of a save would be lost. The run's own error wins
/// over a flush error.
fn flush_after<T>(machine: &mut Machine, result: anyhow::Result<T>) -> anyhow::Result<T> {
    match (result, flush_saves(machine)) {
        (Ok(value), Ok(())) => Ok(value),
        (Ok(_), Err(flush)) => Err(flush).context("saving SRAM"),
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(flush)) => {
            log::warn!("saving SRAM after the error failed too: {flush:#}");
            Err(error)
        }
    }
}

/// Runs `frames` frames without a window or audio (or fewer: a replay played ends the run with
/// its last frame), optionally writing the last frame as a BMP. Without a replay no button is
/// pressed.
pub fn run_headless(
    rom: Vec<u8>,
    frames: u64,
    screenshot: Option<&Path>,
    hooks: Option<&HookSetup>,
    mut session: Session,
) -> anyhow::Result<RunStats> {
    let mut machine = new_machine(rom, hooks, &mut session)?;
    let result = (|| {
        for _ in 0..frames {
            if session.playback_over(&machine) {
                log::info!("the replay ends at frame {}", machine.frame_count());
                break;
            }
            session.run_frame(&mut machine, Joypad::default(), &mut NullAudio)?;
        }
        if let Some(path) = screenshot {
            write_bmp(path, machine.frame())?;
        }
        Ok(())
    })();
    let result = flush_after(&mut machine, result);
    session.finish(result)?;
    Ok(machine.hook_stats())
}

/// Minimal 24-bit BMP writer (no image dependency).
pub fn write_bmp(path: &Path, frame: ssd_oracle::Frame<'_>) -> anyhow::Result<()> {
    let (w, h) = (frame.size.width as usize, frame.size.height as usize);
    let row = (w * 3).div_ceil(4) * 4;
    let size = 54 + row * h;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54_u32.to_le_bytes());
    out.extend_from_slice(&40_u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&24_u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for y in (0..h).rev() {
        for x in 0..w {
            let p = frame.pixels[y * w + x];
            out.extend_from_slice(&[p.b, p.g, p.r]);
        }
        out.resize(out.len() + (row - w * 3), 0);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out)?;
    Ok(())
}

fn window_title(speed: Speed, slot: u8) -> String {
    format!("{} — ×{} — slot {}", crate::TITLE, speed.multiplier(), slot)
}

/// Writes the machine state to the slot file, with the HD menus' part of it, `session` (see [`saves::write_state`]).
fn write_slot(slot: u8, bytes: &[u8], session: Option<&[u8]>) -> anyhow::Result<PathBuf> {
    let path = hotkeys::state_path(slot);
    saves::write_state(&path, bytes, session)?;
    Ok(path)
}

/// The HD menus' part of the state at `state`, if it has one.
fn read_session(state: &std::path::Path) -> Option<Vec<u8>> {
    std::fs::read(saves::session_path(state)).ok()
}

/// A state replaces the menu and the scene it covered, even if it has no HD files.
fn restore_menu(hd: &mut Hd, machine: &mut Machine, session: Option<&[u8]>, field: Option<&[u8]>) {
    hd.reset();
    hd.load_field(field);
    if let Some(session) = session
        && let Err(e) = hd.restore_session(session, machine)
    {
        log::warn!("the bag and the cheats of the state were not restored: {e:#}");
    }
}

/// Loads the slot file; on any error the machine is left untouched.
fn load_state(machine: &mut Machine, slot: u8) -> anyhow::Result<()> {
    let path = hotkeys::state_path(slot);
    let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    machine.load_state(&bytes).with_context(|| format!("loading {}", path.display()))
}

/// Puts the battery save `kept` back into the machine after a state was loaded over it (see [`saves::kept_battery`]).
fn keep_battery_save(machine: &mut Machine, kept: &[u8]) {
    let battery = saves::kept_battery(
        kept,
        machine.sram().unwrap_or_default(),
        saves::slot_being_saved(machine.wram()),
    );
    if let Err(error) = machine.write_sram(0, &battery) {
        log::warn!("the saves were not put back after the state: {error}");
    }
}

/// A state kept in memory in a run that writes no files.
struct KeptState {
    machine: Vec<u8>,
    session: Option<Vec<u8>>,
    field: Option<Vec<u8>>,
}

/// What the windowed loop keeps between iterations besides the machine.
struct WindowState {
    controls: Controls,
    panel: PanelState,
    watch: DivergenceWatch,
    /// What the game did, for the log.
    journal: crate::journal::Journal,
    /// One frame to run although paused ("next frame").
    step_once: bool,
    /// A state was loaded or the machine replaced: the sound still queued is from before it.
    sound_stale: bool,
    /// The frames the header and the Routines tab show figures of.
    history: FrameHistory,
    /// The mean instructions the routines measured, by name: given to every table and machine that
    /// replaces the one they were measured on (see [`keep_means`]).
    means: BTreeMap<String, f64>,
    /// Whether the end of the replay being played has been logged.
    replay_over_logged: bool,
    /// The HD menus of Enhanced mode, and the 16:9 view of the run; `None` in Classic.
    hd: Option<Hd>,
    /// The last frame's 16:9 view and the frame count it was made at: the window shows it while
    /// the machine is at that frame (after a state is loaded, the PPU's own frame until one runs).
    view: Option<(u64, WideFrame)>,
    /// Whether the Enhanced picture is drawn at a scale (`--hd-scale`): it is the Classic frame's
    /// proportions, so the 16:9 view is not made and the menus' backdrop is the PPU's own frame.
    scaled: Option<HdOptions>,
    /// The Enhanced picture of the last frame in the 16:9 view (with `--hd-scale` in Enhanced
    /// mode) and the frame count it was made at.
    hd_view: Option<(u64, ssd_hd::world::SharedHd)>,
    /// Where the time of the frame loop went since the counters were last taken (the bench).
    stages: Stages,
    /// The last frames run were a fast-forward's batch (see [`run_frames`]).
    fast_forward: bool,
    /// The game runs at speed 1: a batch is frames the clock owes (a screen slower than the game), not a
    /// fast-forward, so every frame's sound is heard (see [`run_frames`]).
    real_time: bool,
    /// The Video page's choices as the run shows them (the command line's scale and look included).
    video: VideoSettings,
    /// The choices the PC file held when they were last read: the player's changes are measured from them.
    video_saved: VideoSettings,
    /// The window is to be told of a change of the choices.
    video_apply: bool,
    /// The watch that steps the Remastered picture down on a device too slow for it (Android, while the player has not
    /// chosen a scale; see [`crate::auto_scale`]).
    auto_scale: Option<AutoScale>,
    kept_states: BTreeMap<u8, KeptState>,
    /// The player's save on its way to the disk.
    saves: saves::Writes,
    /// The keys and buttons of the player's Controls page.
    bindings: Bindings,
    /// The Controls page changed the map: the keys held under the old one are let go.
    release_input: bool,
    /// Confirm/Cancel held while in an HD menu, masked before turbo until physically released.
    hd_swallow_a: bool,
    hd_swallow_b: bool,
    /// The touch controls (M9): off unless the run has them (Android, or `--touch-ui`).
    touch: Touch,
    /// The turbo of held buttons (Options > Controls > Turbo): how long A and B have been held.
    turbo: crate::turbo::Turbo,
    /// A screenshot asked for, taken once the frame is drawn (windowed runs only).
    shot: Option<screenshot::Kind>,
    /// The window frame being run starts where the picture shown left off: the Enhanced picture on show is that of the
    /// frame the machine is at, so nothing was loaded, reset or stepped since (see [`window_frames`]).
    continuous: bool,
    /// The last frame run left the PPU's pixels undrawn (see [`may_skip_pixels`]): the picture is the one drawn from the
    /// render log, and [`Machine::frame`] holds an older frame.
    ppu_stale: bool,
    /// The last frame run was one the Enhanced picture refuses with the PPU's pixels undrawn: the window keeps the
    /// picture it had, for that one frame.
    held_picture: bool,
    /// The picture on show has an HD screen over windows of the original's (see [`Hd::covers`]).
    covered: bool,
    /// What the last frame run started with, for the picture drawn after it (`--hd-scale`).
    frame_start: Option<FrameStart>,
    /// The frames left in which the PPU draws its pixels whatever the run (see [`may_skip_pixels`]): a frame the
    /// Enhanced picture refused was seen lately.
    compose_hold: u32,
}

/// The time the frame loop spent in its first stages: the HD menu's driver, the machine's frames,
/// the figures of the Routines tab, and the Enhanced picture of the frame shown.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Stages {
    pub driver: Duration,
    pub emulate: Duration,
    pub history: Duration,
    pub hd: Duration,
}

impl Stages {
    /// Everything the frames cost: what the speed multiplies.
    pub fn frames(&self) -> Duration {
        self.driver + self.emulate + self.history + self.hd
    }
}

impl WindowState {
    fn new(controls: Controls) -> Self {
        Self {
            controls,
            panel: PanelState::default(),
            watch: DivergenceWatch::default(),
            journal: crate::journal::Journal::default(),
            step_once: false,
            sound_stale: false,
            history: FrameHistory::default(),
            means: BTreeMap::new(),
            replay_over_logged: false,
            hd: None,
            view: None,
            scaled: None,
            hd_view: None,
            stages: Stages::default(),
            fast_forward: false,
            real_time: false,
            video: VideoSettings::default(),
            video_saved: VideoSettings::default(),
            video_apply: false,
            auto_scale: None,
            kept_states: BTreeMap::new(),
            saves: saves::Writes::default(),
            bindings: Bindings::default(),
            release_input: false,
            hd_swallow_a: false,
            hd_swallow_b: false,
            turbo: crate::turbo::Turbo::default(),
            touch: Touch::new(
                false,
                touch::settings::Settings::default(),
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(932.0, 430.0)),
            ),
            shot: None,
            continuous: false,
            ppu_stale: false,
            held_picture: false,
            covered: false,
            frame_start: None,
            compose_hold: 0,
        }
    }

    /// The file is in landscape order at launch. Afterwards, a turn exchanges
    /// the two choices, but a resize in the same orientation leaves them alone.
    fn orient_video(&mut self, before: touch::settings::Orient) {
        if self.touch.orient() != before
            && let Some(hd) = &mut self.hd
        {
            hd.turn_screen();
            let values = hd.driver().options().pc.clone();
            self.video_changed(&values);
        }
    }

    /// The file always keeps the landscape choice in the original key, even
    /// when a change to the touch layout or language writes it in portrait.
    fn settings_for_file(&self, mut values: Values) -> Values {
        if self.hd.is_some()
            && self.touch.enabled
            && self.touch.orient() == touch::settings::Orient::Portrait
        {
            crate::options::video::swap_aspects(&mut values);
        }
        values
    }

    fn write_settings(&self, values: Values) -> anyhow::Result<()> {
        crate::options::write_settings(&self.settings_for_file(values))
    }

    /// The Video page changed to the PC file's `values`: what the player changed takes effect, and the picture is
    /// made at the new scale and look from the next frame.
    fn video_changed(&mut self, values: &Values) {
        let new = VideoSettings::from_values(values);
        if self.video_saved.aspect != new.aspect
            && let Some(hd) = &mut self.hd
        {
            hd.set_aspect(new.aspect);
        }
        self.video.follow(&self.video_saved, &new);
        // A scale the player chooses ends the watch
        if values.get("video.scale").is_some() {
            self.auto_scale = None;
        }
        self.video_saved = new;
        if self.scaled.is_some() {
            self.scaled = Some(self.video.hd());
        }
        self.video_apply = true;
    }

    /// The watch's step down to `scale` ([`crate::auto_scale`]): the picture is made at it from the next frame, it is
    /// the Video page's choice from now on (the caller stores it), the watch ends and a notice tells the player.
    fn scale_stepped_down(&mut self, scale: u32, now: f64) {
        self.auto_scale = None;
        (self.video.scale, self.video_saved.scale) = (scale, scale);
        if self.scaled.is_some() {
            self.scaled = Some(self.video.hd());
        }
        self.video_apply = true;
        self.panel.push_long_notice(scale_notice(scale), now);
    }
}

/// What the player reads when the picture steps down to `scale` by itself.
fn scale_notice(scale: u32) -> String {
    format!("Picture scale lowered to {scale}x for smoother play. Change it in Options > Video.")
}

/// The HD layer of a run: built from the ROM only in Enhanced mode, so Classic does not read the
/// catalogue at all.
fn hd_layer(rom: &[u8], ruleset: Ruleset) -> anyhow::Result<Option<Hd>> {
    ruleset.is_enhanced().then(|| Hd::new(rom, ruleset)).transpose()
}

/// The session of a run with `ruleset`: a recording is made in its mode, and a replay recorded in the
/// enhanced mode needs it.
fn enhanced_session(session: &mut Session, ruleset: Ruleset) -> anyhow::Result<()> {
    if ruleset.is_enhanced() {
        session.set_mode(MODE_ENHANCED);
    }
    anyhow::ensure!(
        session.playback_mode() != MODE_ENHANCED || ruleset.is_enhanced(),
        "the replay was recorded in the enhanced mode: play it with --mode enhanced"
    );
    Ok(())
}

/// What the HD menu does for a frame: its joypad, and the host events made before the frame, which
/// the session applies. The menu runs on every frame, so its bag and the original's list stay in
/// step. A replay that plays gives its recorded joypad and events, and its recorded bind goes to the
/// bag and its recorded cheats to the run. A save that changed its bag or its cheats is kept in the sidecar
/// files, unless a replay plays (and a run that does not persist writes none: see [`hd::write_beside`]).
fn hd_frame(
    state: &mut WindowState,
    machine: &mut Machine,
    session: &Session,
    live: Joypad,
) -> (Joypad, Vec<HostEvent>) {
    let playing = session.is_playing();
    let Some(hd) = state.hd.as_mut() else { return (live, Vec::new()) };
    if !playing {
        hd.stop_replaying();
    }
    // The 16:9 view needs the PPU's render log of every frame, from its start (output only)
    machine.set_line_log(true);
    // The cheat wrappers belong to an Enhanced run's hook table, whatever table the run has now: a change of
    // the table (a hook mode, the start of a recording) takes them out, so they go back before the frame.
    ensure_cheats(machine);
    hd.note_cheats(machine.wram());
    // The save editor: it opens only when no replay plays or records, and a write it made goes to the machine's cartridge save
    // and its sidecar files, which `take_editor_commit` re-keyed, are written; `ssd.sav` follows after the frame.
    hd.allow_editor(!playing && state.panel.replays.recording.is_none());
    hd.set_level_cap(ssd_game::mods::level_cap_in(|address| machine.peek(address).unwrap_or(0)));
    let rules = ssd_game::mods::chapter_levels_in(|address| machine.peek(address).unwrap_or(0));
    hd.set_level_curve(rules.map(|rules| rules.exp_at_48));
    if let Some(commit) = hd.take_editor_commit() {
        if let Err(error) = machine.write_sram(0, &commit.sram) {
            log::warn!("the save editor's write did not reach the cartridge save: {error}");
        }
        state.saves.save(hd, saves::Beside::ALL);
    }
    if !playing {
        hd.offer_powers(machine.wram(), |address| machine.peek(address).unwrap_or(0));
    }
    hd.see(machine.wram(), machine.vram());
    let frame = hd.frame(machine.wram(), machine.sram(), live);
    let beside = sidecar_writes(&frame, playing);
    if let Some((slot, _)) = frame.saved_mods.filter(|_| !playing) {
        log::info!("game saved in slot {}", u32::from(slot) + 1);
    }
    let settings = frame.settings.clone().filter(|_| !playing);
    let (pad, events) = match session.playback_at(machine.frame_count()) {
        Some((pad, events)) => {
            for event in &events {
                if let HostEvent::App { tag, payload } = event
                    && let Err(error) = hd.replay_event(*tag, payload, machine.wram())
                {
                    log::warn!("the replay's bag or cheats event failed: {error:#}");
                }
            }
            (pad, events)
        }
        None => {
            // The game silences its own music only for the themes the music pack has a track for.
            let mut events = frame.events;
            events.extend(ssd_game::mods::music::host_write(machine.wram(), music::mask()));
            (frame.pad, events)
        }
    };
    // The ending of the game (the event of `ssd_game::mods::chapter`): the `completed` file of the saves folder. The end
    // of a chapter (`chapter.end`): the chapter's own.
    for event in &events {
        let HostEvent::App { tag, .. } = event else { continue };
        if matches!(
            *tag,
            ssd_game::mods::chapter::COMPLETED_TAG
                | ssd_game::mods::chapter::CHAPTER_END_TAG
                | ssd_game::mods::chapter::CHAPTER_ROAM_TAG
        ) {
            log::info!("the game or the chapter is completed (event {tag:#x})");
        }
        match *tag {
            ssd_game::mods::chapter::COMPLETED_TAG => {
                if let Err(error) = crate::chapter::write_completed() {
                    log::warn!("the completion of the game is not recorded: {error:#}");
                }
            }
            tag @ (ssd_game::mods::chapter::CHAPTER_END_TAG
            | ssd_game::mods::chapter::CHAPTER_ROAM_TAG) => {
                // The end save first: a completed chapter is read from it.
                if let Err(error) = crate::chapter::write_end_save(machine.wram(), hd.bag()) {
                    log::warn!("the end save of the chapter is not written: {error:#}");
                }
                match crate::chapter::write_chapter_completed() {
                    Ok(Some(id)) => {
                        hd.chapter_completed(&id, tag == ssd_game::mods::chapter::CHAPTER_ROAM_TAG);
                    }
                    Ok(None) => log::warn!("a chapter ended in a run that plays none"),
                    Err(error) => {
                        log::warn!("the completion of the chapter is not recorded: {error:#}");
                    }
                }
            }
            _ => {}
        }
    }
    // The game finished a Save: a copy of the one before it, then the files beside it. `ssd.sav` follows (`run_frames`).
    if beside.any() {
        state.saves.save(hd, beside);
    }
    if let Some(values) = settings.as_ref() {
        hd.follow_language(values);
        state.touch.apply_settings(touch::settings::Settings::from_values(values));
        let map = Bindings::from_values(values);
        if map != state.bindings {
            state.bindings = map;
            state.release_input = true;
        }
    }
    if let Some(settings) = settings
        && let Err(error) = state.write_settings(settings)
    {
        log::warn!("{error:#}");
    }
    if let Some(values) = frame.video.as_ref() {
        state.video_changed(values);
    }
    (pad, events)
}

/// The keys of the touch MENU's windows pressed since `previous`: the d-pad, A and B, as the HD menus read them.
fn touch_keys(previous: Joypad, now: Joypad) -> Vec<touch::PadKey> {
    hd::keys_pressed(previous, now)
        .into_iter()
        .filter_map(|key| match key {
            ssd_menus::Key::Up => Some(touch::PadKey::Up),
            ssd_menus::Key::Down => Some(touch::PadKey::Down),
            ssd_menus::Key::Left => Some(touch::PadKey::Left),
            ssd_menus::Key::Right => Some(touch::PadKey::Right),
            ssd_menus::Key::Confirm => Some(touch::PadKey::Confirm),
            ssd_menus::Key::Cancel => Some(touch::PadKey::Back),
            _ => None,
        })
        .collect()
}

/// A finger's place in SDL's normalised window coordinates, in egui points.
fn touch_point(video: &video::Video, x: f32, y: f32) -> egui::Pos2 {
    let screen = video.screen_points();
    egui::pos2(screen.min.x + x * screen.width(), screen.min.y + y * screen.height())
}

/// Writes the touch controls' choices and layout into the PC settings file (`ssd.settings`), keeping the other keys
/// and the copy the HD menus hold, so the Options screen does not write the old layout back.
fn persist_touch(state: &mut WindowState) {
    let values = hd::updated_settings(state.hd.as_mut(), |pc| state.touch.settings.store(pc));
    if let Err(error) = state.write_settings(values) {
        log::warn!("the touch layout was not saved: {error:#}");
    }
}

/// Stores `scale` as the Video page's choice in the PC settings file and the copy the HD menus hold: the step down of
/// [`crate::auto_scale`], kept for the next sessions and shown on the page.
fn persist_scale(state: &mut WindowState, scale: u32) {
    let values =
        hd::updated_settings(state.hd.as_mut(), |pc| crate::options::video::store_scale(pc, scale));
    if let Err(error) = state.write_settings(values) {
        log::warn!("the lower scale was not saved: {error:#}");
    }
}

/// Forgets the language in the PC settings file and the HD menus' copy of it, so the next start asks for it again.
fn forget_language(state: &mut WindowState) {
    let values = hd::updated_settings(state.hd.as_mut(), |pc| pc.remove(ssd_menus::Language::KEY));
    if let Err(error) = state.write_settings(values) {
        log::warn!("the language was not forgotten: {error:#}");
    }
}

/// A restart that is not the Data packs screen's (Restart, Change language, a setup page): in a chapter session the next
/// run is this one again, so the game stays in the chapter. Only "Main game" leaves it.
#[cfg(target_os = "android")]
fn keep_chapter() {
    if crate::chapter::id().is_some() {
        crate::packs::ask_android_same_run();
    }
}

/// Which sidecar files a frame writes: the files of the saves the frame wrote, and none while a replay plays (the
/// replay's own events carry the bookkeeping, and the saves' sidecars stay as they are).
fn sidecar_writes(frame: &ssd_game::menu::driver::Frame, playing: bool) -> saves::Beside {
    saves::Beside {
        bags: frame.saved.is_some() && !playing,
        cheats: (frame.saved_cheats.is_some() || frame.saved_options) && !playing,
        mods: frame.saved_mods.is_some() && !playing,
    }
}

/// Puts the cheat wrappers and the pack redirectors into the hook table of `machine` when the table lacks
/// them (see [`hd_frame`]). Only the Enhanced run calls it: Classic gets neither.
fn ensure_cheats(machine: &mut Machine) {
    let table = machine.hook_table();
    if ssd_game::cheats::installed_in(table) && ssd_game::mods::installed_in(table) {
        return;
    }
    let mut table = machine.hook_table().cloned().unwrap_or_else(ssd_oracle::HookTable::new);
    ssd_game::cheats::install(&mut table);
    ssd_game::mods::install(&mut table);
    machine.set_hook_table(Some(table));
}

/// The textures of the HD layer, with the `shape` the window gives the game's picture: a menu's backdrop is that picture.
fn shaped_art(hd: Option<&mut Hd>, video: VideoSettings) -> Option<&mut hd::Art> {
    let art = hd?.art();
    let mut shape = video.shape();
    // The menu keeps an earlier picture, which may have different sides from the live frame.
    shape.crop |= video.aspect == Aspect::Fill && art.bordered();
    art.set_shape(shape);
    Some(art)
}

/// The HD layer of a frame: the menu on screen, else the field's overlay, with the textures they paint with.
fn frame_layer<'a>(
    scene: Option<&'a ssd_menus::DrawList>,
    overlay: Option<&'a ssd_menus::DrawList>,
    art: Option<&'a mut hd::Art>,
) -> Option<ui::Layer<'a>> {
    let (list, menu) = match (scene, overlay) {
        (Some(list), _) => (list, true),
        (None, Some(list)) => (list, false),
        (None, None) => return None,
    };
    art.map(|art| ui::Layer { list, art, menu })
}

/// What the windowed loop works with besides the machine and the window.
struct Env<'a> {
    /// The ROM: the panel starts machines from it and checks replays with it.
    rom: &'a [u8],
    /// The symbols and the hook modes, if the symbols file could be read.
    switch: Option<&'a HookSwitch>,
    /// The verification run in progress, if one is.
    verify: Option<LockstepRun>,
}

impl Env<'_> {
    fn symbols(&self) -> Option<&Symbols> {
        self.switch.map(|switch| switch.symbols().as_ref())
    }

    fn divergence_dir(&self) -> PathBuf {
        self.switch.map_or_else(
            || PathBuf::from(DEFAULT_DIVERGENCE_DIR),
            |switch| switch.divergence_dir().to_path_buf(),
        )
    }
}

/// Sets what the controls and the hook switch allow from the session, the machine and the
/// verification run.
fn refresh_controls(state: &mut WindowState, session: &Session, machine: &Machine, env: &Env<'_>) {
    let recording = session.is_recording();
    let verifying = env.verify.is_some();
    // Loading waits while a replay records or plays, and comes back once the replay has ended.
    state.controls.load_allowed =
        !recording && (!session.is_playing() || session.playback_over(machine));
    state.controls.verifying = verifying;
    state.controls.can_step = !recording && !verifying;
    state.controls.freezes_allowed = !session.is_active();
    state.controls.hooks_switch = if recording {
        HooksSwitch::Locked("A recording needs the original code: hooks cannot change.")
    } else if env.switch.is_none() {
        HooksSwitch::Locked("The symbols file could not be read: hooks cannot change.")
    } else {
        HooksSwitch::Allowed
    };
}

/// Carries out what an action asks for: the controls and the panel change in `state`, the
/// machine (state files, hook mode, steps, breakpoints, replays) here.
#[allow(clippy::too_many_arguments)]
fn apply_action(
    action: PanelAction,
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    env: &mut Env<'_>,
    live: Joypad,
    audio: &mut dyn AudioSink,
) {
    match action {
        PanelAction::Debug(action) => {
            debug_action(action, state, machine, session, env, live, audio);
        }
        PanelAction::Replay(action) => replay_action(action, state, machine, session, env),
        _ => apply_controls(action, state, machine, env),
    }
}

/// The actions the emulation controls and the hotkeys make.
fn apply_controls(
    action: PanelAction,
    state: &mut WindowState,
    machine: &mut Machine,
    env: &Env<'_>,
) {
    let was_paused = state.controls.paused;
    match state.controls.apply(action, &mut state.panel) {
        None if action == PanelAction::LoadState => {
            log::warn!("loading a state is off while recording, and while a replay plays");
        }
        None => {}
        Some(Effect::StepFrame) => state.step_once = true,
        Some(Effect::BattleCheats) => {
            let opened = ssd_game::gameplay::in_battle(machine.wram())
                && state.hd.as_mut().is_some_and(crate::hd::Hd::open_battle_cheats);
            if !opened {
                log::info!("the Cheats open over a battle in Enhanced, while the game is in one");
            }
        }
        Some(Effect::Screenshot(kind)) => {
            // A screenshot is not a save, but only a window has a picture to take: a headless, snapshot or
            // replay run (which does not persist) writes nothing.
            if paths::persists() {
                state.shot = Some(kind);
            } else {
                log::info!("a run that does not persist takes no screenshot");
            }
        }
        Some(Effect::Save(slot)) => {
            // The HD menus' part of the state (the bag, the cheats), which the machine's state does not hold.
            let session = state.hd.as_ref().and_then(Hd::session_bytes);
            let bytes = state_bytes(machine, skipped_frame(machine, state.ppu_stale));
            if paths::persists() {
                match write_slot(slot, &bytes, session.as_deref()) {
                    Ok(path) => {
                        saves::write_field(&path, state.hd.as_ref(), machine.wram());
                        log::info!("state saved to {}", path.display());
                    }
                    Err(e) => {
                        log::warn!("saving state failed: {e:#}");
                        let reason = e.root_cause();
                        state.saves.tell(format!("State {slot} was not saved ({reason})."));
                    }
                }
            } else {
                // A run that does not persist keeps the state in memory: no state file is written.
                let field = state
                    .hd
                    .as_ref()
                    .filter(|hd| hd.covers(machine.wram()))
                    .and_then(Hd::field_bytes);
                state.kept_states.insert(slot, KeptState { machine: bytes, session, field });
                log::info!("state of slot {slot} kept in memory: this run writes no state file");
            }
        }
        Some(Effect::Load(slot)) => {
            // In Remastered a state goes back in the game and not in the saves: the cartridge keeps the battery save it
            // has now. In Classic a state is the console's whole state, its battery save included, as it always was.
            let battery = state.hd.is_some().then(|| {
                save_sram(machine);
                machine.sram().map(<[u8]>::to_vec)
            });
            // A state this run kept is loaded from memory; any other is read from the states folder.
            let kept = state.kept_states.get(&slot);
            let loaded = match kept {
                Some(kept) => machine.load_state(&kept.machine).map_err(anyhow::Error::from),
                None => load_state(machine, slot),
            };
            match loaded {
                Ok(()) => {
                    if let Some(battery) = battery.flatten() {
                        keep_battery_save(machine, &battery);
                    }
                    // The stop banner described the position the load has just left.
                    state.panel.debug.clear_banner();
                    if let Some(hd) = state.hd.as_mut() {
                        if let Some(kept) = kept {
                            restore_menu(
                                hd,
                                machine,
                                kept.session.as_deref(),
                                kept.field.as_deref(),
                            );
                        } else {
                            let path = hotkeys::state_path(slot);
                            let session = read_session(&path);
                            if session.is_none() {
                                log::warn!(
                                    "the state of slot {slot} has no bag and cheats beside it (slot{slot}.hd): they are those of the save it was made on, or start anew"
                                );
                            }
                            restore_menu(
                                hd,
                                machine,
                                session.as_deref(),
                                saves::read_field(&path).as_deref(),
                            );
                        }
                    }
                    rebase_picture(state, machine);
                    state.sound_stale = true;
                    // A state saved by an older version can hold the pixels of an earlier scene, which Remastered left
                    // in the PPU's buffer (one saved now holds its own picture): while paused, one frame runs to draw
                    // the loaded scene (as Next frame does). Not under the debug panel, where a load gives the state
                    // exactly as saved.
                    if state.hd.is_some() && state.controls.paused && !state.panel.open {
                        state.step_once = true;
                    }
                    log::info!("state loaded from slot {slot}");
                }
                Err(e) => {
                    log::warn!("loading state failed: {e:#}");
                    if crate::chapter::made_with_other_data(&format!("{e:#}"))
                        && let Some(hd) = state.hd.as_mut()
                    {
                        hd.show_note(crate::hd::SLOT_STATE_NOTE);
                    }
                }
            }
        }
        Some(Effect::SetHooks(mode)) => {
            let Some(switch) = env.switch else { return };
            keep_means(state, machine);
            match switch.apply(machine, mode) {
                Ok(()) => {
                    after_table_change(state, machine);
                    log::info!("hooks: {}", mode.label());
                    state.controls.set_hooks(mode);
                }
                Err(e) => log::warn!("changing the hook mode failed: {e:#}"),
            }
        }
        Some(Effect::SetRoutineMode { key, mode }) => {
            let Some(switch) = env.switch else { return };
            let rows = tab_routines::rows_of(machine, Some(switch.symbols().as_ref()));
            let Some(modes) = tab_routines::mode_change(&rows, key, mode) else { return };
            let name = rows.iter().find(|row| row.key == key).map_or("?", |row| row.name.as_str());
            keep_means(state, machine);
            match switch.apply_modes(machine, &modes) {
                Ok(()) => {
                    after_table_change(state, machine);
                    log::info!("routine {name}: {}", HooksArg::of(mode).label());
                    match tab_routines::uniform_mode(&modes) {
                        Some(all) => state.controls.set_hooks(all),
                        None => state.controls.set_mixed(),
                    }
                }
                Err(e) => log::warn!("changing the mode of {name} failed: {e:#}"),
            }
        }
        Some(Effect::FreezeSelected) => {
            let symbols = env.symbols();
            let memory = &mut state.panel.memory;
            match tab_memory::new_freeze(machine, memory.selection, symbols) {
                Ok(freeze) => {
                    let mut all = memory.active_freezes();
                    all.push(freeze.freeze.clone());
                    match machine.set_freezes(all) {
                        Ok(()) => {
                            log::info!("frozen: {}", freeze.name);
                            memory.add_freeze(freeze);
                        }
                        Err(e) => memory.message = Some(e.to_string()),
                    }
                }
                Err(message) => memory.message = Some(message),
            }
        }
        Some(Effect::ApplyFreezes) => {
            let memory = &mut state.panel.memory;
            if let Err(e) = machine.set_freezes(memory.active_freezes()) {
                memory.message = Some(e.to_string());
            }
        }
    }
    if was_paused && !state.controls.paused {
        state.panel.debug.clear_banner();
    }
}

/// Whether a routine of the machine is checked against the original, so that a divergence is to
/// be reported.
fn any_verify(machine: &Machine) -> bool {
    machine.hook_table().is_some_and(|table| table.entries().any(|e| e.mode == HookMode::Verify))
}

/// The mode of every routine in the machine's hook table, by name (none without a table).
fn routine_modes(machine: &Machine) -> Vec<(String, HookMode)> {
    machine.hook_table().map_or_else(Vec::new, |table| {
        table.entries().map(|entry| (entry.name.clone(), entry.mode)).collect()
    })
}

/// Keeps the mean instructions `machine` has measured, before its table or the machine itself is
/// replaced: a table change drops the counters of the routines it does not keep, and a new machine
/// has none. [`after_table_change`] gives them to the one that replaces it.
fn keep_means(state: &mut WindowState, machine: &Machine) {
    keep_measured(&mut state.means, &machine.hook_stats());
}

/// Records the routines of `stats` that have a measured mean ([`HookStats::mean_instructions`]).
fn keep_measured(means: &mut BTreeMap<String, f64>, stats: &[(String, HookStats)]) {
    for (name, counters) in stats {
        if counters.mean_instructions > 0.0 {
            means.insert(name.clone(), counters.mean_instructions);
        }
    }
}

/// What a table or machine change re-bases once it is in place: the kept means go back to the
/// machine; the window's idle RNG share restarts, as the machine's own per-frame figures do; and
/// the divergence watch takes the counts it finds for its baseline, so only later divergences are
/// news.
fn after_table_change(state: &mut WindowState, machine: &mut Machine) {
    let means: Vec<(String, f64)> =
        state.means.iter().map(|(name, mean)| (name.clone(), *mean)).collect();
    machine.set_mean_instructions(&means);
    state.history.rebase(tab_routines::idle_rng_total(machine));
    state.watch.reseed(&machine.hook_stats());
}

/// Saves the SRAM of `machine` before it is replaced: the machine that takes its place may load the
/// same save file.
fn save_sram(machine: &mut Machine) {
    if let Err(error) = flush_saves(machine) {
        log::warn!("saving SRAM failed: {error:#}");
    }
}

/// What the Routines tab keeps of a frame the machine rendered: its statistics and the idle RNG's
/// share of its Rust instructions (see [`FrameHistory::record`]).
fn note_render(history: &mut FrameHistory, machine: &Machine) {
    history.record(machine.last_frame_stats(), tab_routines::idle_rng_total(machine));
}

/// The WRAM the Memory tab marks changed bytes against, while the tab is shown; hidden, the
/// baseline is dropped instead.
fn note_wram(state: &mut WindowState, machine: &Machine) {
    let shown = state.panel.open && state.panel.tab == Tab::Memory;
    if shown {
        state.panel.memory.observe(machine.frame_count(), machine.wram());
    } else {
        state.panel.memory.forget();
    }
}

/// What the snapshot paths note after each frame they run: the statistics, the WRAM and the view.
fn observe(state: &mut WindowState, machine: &Machine) {
    note_render(&mut state.history, machine);
    note_wram(state, machine);
    note_view(state, machine, Draw::Now);
}

/// What the 16:9 view does with the frame that just ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Draw {
    /// Draw it: it is the one the window shows.
    Now,
    /// Only follow its work RAM: another frame follows before the window draws.
    Skip,
    /// Draw the frame skipped last, after all: the run stopped on it.
    Again,
    /// Draw the frame skipped last in the background, and show the picture drawn the time before:
    /// a fast-forward shows its pictures a window frame late, so its drawing does not hold up the
    /// frames that follow.
    Later,
    /// As [`Draw::Later`] for a run at its own speed (Latency Smooth): the picture of the frame before is waited for
    /// when it is not done, so no frame is dropped, and the drawing of this one overlaps the next window frame's.
    Next,
}

/// A state load can land on the same frame number in a different scene. Forget the pictures
/// from before the load. The next frame starts with the restored map, camera and game mode,
/// just as if the preceding frame had run without being drawn.
fn rebase_picture(state: &mut WindowState, machine: &Machine) {
    state.view = None;
    state.hd_view = None;
    state.frame_start = None;
    follow_touch_scene(state, machine);
    if let Some(hd) = state.hd.as_mut() {
        hd.rebase_frame(machine.wram());
    }
}

/// The touch controls were laid out for the scene before a state load or a new machine, and are drawn after it.
fn follow_touch_scene(state: &mut WindowState, machine: &Machine) {
    if state.touch.enabled {
        state.touch.set_battle(ssd_game::gameplay::in_battle(machine.wram()));
    }
}

/// The 16:9 view of the frame that just ran, in Enhanced mode: the picture the window shows, and
/// the backdrop of the HD menus. A frame that is [`Draw::Skip`]ped costs the state's upkeep only:
/// the picture of a fast-forward's batch is that of its last frame.
fn note_view(state: &mut WindowState, machine: &Machine, draw: Draw) {
    let Some(hd) = state.hd.as_mut() else { return };
    if draw == Draw::Skip {
        hd.skip_frame(machine.wram());
        return;
    }
    if let Some(options) = state.scaled {
        // The Enhanced picture in the 16:9 view; a frame it refuses is drawn as the 256-wide one
        let view = match draw {
            Draw::Again => hd.redraw_frame_hd_shared(machine.frame_log(), options),
            Draw::Later => hd.redraw_frame_hd_pipelined(machine.frame_log(), options),
            Draw::Next => hd.redraw_frame_hd_next(machine.frame_log(), options),
            _ => hd.note_frame_hd_shared(machine.wram(), machine.frame_log(), options),
        };
        if matches!(draw, Draw::Again | Draw::Later | Draw::Next) && view.is_none() {
            if matches!(draw, Draw::Later | Draw::Next) || state.held_picture {
                // No picture came back yet (or the frame is refused and the PPU did not draw it): the window keeps
                // showing the last one
                if let Some((frame, _)) = state.hd_view.as_mut() {
                    *frame = machine.frame_count();
                }
            }
            return;
        }
        state.hd_view = view.map(|view| (machine.frame_count(), view));
        match current_hd_view(state.hd_view.as_ref(), machine) {
            Some(view) => hd.note_field_picture(view),
            None => hd.note_field(&machine.frame()),
        }
        return;
    }
    let view = match draw {
        Draw::Again | Draw::Later | Draw::Next => hd.redraw_frame(machine.frame_log()),
        _ => hd.note_frame(machine.wram(), machine.frame_log()),
    };
    if matches!(draw, Draw::Again | Draw::Later | Draw::Next) && view.is_none() {
        return;
    }
    state.view = view.map(|view| (machine.frame_count(), view));
    let view = current_view(state.view.as_ref(), machine);
    hd.note_field(&game_frame(view, machine));
}

/// The Enhanced 16:9 view of the machine's frame, if it was made at the frame the machine is at.
fn current_hd_view<'a>(
    view: Option<&'a (u64, ssd_hd::world::SharedHd)>,
    machine: &Machine,
) -> Option<&'a ssd_hd::world::SharedHd> {
    view.filter(|(frame, _)| *frame == machine.frame_count()).map(|(_, view)| view)
}

/// The 16:9 view of the machine's frame, if the view was made at the frame the machine is at.
fn current_view<'a>(
    view: Option<&'a (u64, WideFrame)>,
    machine: &Machine,
) -> Option<&'a WideFrame> {
    view.filter(|(frame, _)| *frame == machine.frame_count()).map(|(_, view)| view)
}

/// The picture of the game the window shows: the 16:9 view of the frame when there is one, else
/// the PPU's own frame.
fn game_frame<'a>(view: Option<&'a WideFrame>, machine: &'a Machine) -> Frame<'a> {
    match view {
        Some(view) => Frame {
            pixels: &view.frame.pixels,
            size: FrameSize { width: view.frame.width as u32, height: view.frame.height as u32 },
            options: machine.frame().options,
        },
        None => machine.frame(),
    }
}

/// What the header shows of the machine: its frame, the rate, the share of the instructions of the
/// last 60 frames that ran as Rust (none while the means are missing), and its freezes.
fn header_status(machine: &Machine, history: &FrameHistory, fps: f32) -> Status {
    let means_missing = tab_routines::means_missing(machine);
    Status {
        frame: machine.frame_count(),
        fps,
        rust_percent: tab_routines::window_summary(history, means_missing)
            .map(|figures| figures.total),
        means_missing,
        freezes: machine.freezes().len(),
    }
}

// --- the debugger ----------------------------------------------------------------------------

fn debug_action(
    action: DebugAction,
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    env: &Env<'_>,
    live: Joypad,
    audio: &mut dyn AudioSink,
) {
    state.panel.debug.notice = None;
    match action {
        DebugAction::ToggleStopAtInterrupts => {
            let debug = &mut state.panel.debug;
            debug.stop_at_interrupts = !debug.stop_at_interrupts;
        }
        DebugAction::AddBreakpoint => add_breakpoint(state, machine, session, env),
        DebugAction::ToggleBreakpoint(index) => {
            state.panel.debug.toggle(index);
            sync_breakpoints(machine, &state.panel.debug, session.is_recording());
        }
        DebugAction::RemoveBreakpoint(index) => {
            state.panel.debug.remove(index);
            sync_breakpoints(machine, &state.panel.debug, session.is_recording());
        }
        DebugAction::Step(kind) => step(kind, state, machine, session, env, live, audio),
    }
}

fn add_breakpoint(
    state: &mut WindowState,
    machine: &mut Machine,
    session: &Session,
    env: &Env<'_>,
) {
    if session.is_recording() {
        let note = "Breakpoints wait for the recording to end: a recording runs without hooks.";
        state.panel.debug.notice = Some(note.to_owned());
        return;
    }
    let empty = Symbols::default();
    let symbols = env.symbols().unwrap_or(&empty);
    let debug = &mut state.panel.debug;
    let result = debugger::parse_target(&debug.target, symbols)
        .and_then(|key| debug.add(key, debugger::name_of(symbols, key)));
    match result {
        Ok(()) => debug.target.clear(),
        Err(notice) => debug.notice = Some(notice),
    }
    sync_breakpoints(machine, &state.panel.debug, false);
}

/// Sets the enabled breakpoints on the machine and clears the rest. While recording there are
/// none: a recording runs without hooks, and a breakpoint is one.
fn sync_breakpoints(machine: &mut Machine, debug: &debugger::DebugState, recording: bool) {
    let wanted = if recording { Vec::new() } else { debug.enabled_keys() };
    let set: Vec<u32> = machine.breakpoints().iter().copied().collect();
    for key in set {
        if !wanted.contains(&key) {
            machine.clear_breakpoint(key);
        }
    }
    for key in wanted {
        machine.set_breakpoint(key);
    }
}

/// One step of the debugger, while paused: into, over or out, with the machine's inputs of the
/// replay (or the live joypad).
fn step(
    kind: StepKind,
    state: &mut WindowState,
    machine: &mut Machine,
    session: &Session,
    env: &Env<'_>,
    live: Joypad,
    audio: &mut dyn AudioSink,
) {
    if !(state.controls.paused && state.controls.can_step) {
        return;
    }
    let options = StepOptions {
        stop_at_interrupts: state.panel.debug.stop_at_interrupts,
        ..StepOptions::default()
    };
    let mut input = |frame: u64| session.input_at(frame, live);
    let result = match kind {
        StepKind::Into => machine.step_into(&mut input, audio),
        StepKind::Over => machine.step_over(&options, &mut input, audio),
        StepKind::Out => machine.step_out(&options, &mut input, audio),
    };
    match result {
        Ok(stepped) => {
            let empty = Symbols::default();
            let symbols = env.symbols().unwrap_or(&empty);
            state.panel.debug.stepped(&stepped, |key| debugger::name_of(symbols, key));
            state.controls.paused = true;
        }
        Err(error) => {
            log::warn!("the step failed: {error}");
            state.panel.debug.notice = Some(format!("The step failed: {error}"));
        }
    }
}

/// A breakpoint stopped the run at `key`: the banner names it, and the machine is paused there.
fn breakpoint_stop(
    state: &mut WindowState,
    machine: &Machine,
    symbols: Option<&Symbols>,
    key: u32,
) {
    let empty = Symbols::default();
    let symbols = symbols.unwrap_or(&empty);
    let name = debugger::name_of(symbols, key);
    // Only a routine the machine dispatches has a mode: the banner says what its step does.
    let mode = machine
        .hook_table()
        .and_then(|table| table.get(key))
        .filter(|entry| matches!(entry.action, HookAction::Routine { .. }))
        .map(|entry| entry.mode);
    state.panel.debug.stopped_at_breakpoint(key, &name, mode);
    state.controls.paused = true;
    state.step_once = false;
}

/// Masks physical A/B held while in an HD menu (`Curtain::Up`, except one the game takes the buttons under, see
/// `Driver::mirrors`) or while its press plan runs (`hd.busy()`), before `turbo` sees the joypad and until physically released. Without this
/// pre-turbo layer, Turbo A/B would pulse the held button off and on, bypassing `Driver`'s own
/// post-turbo swallow latch (which still remains for direct `Driver::frame` callers).
fn swallow_hd_buttons(state: &mut WindowState, raw: Joypad) -> Joypad {
    let mut out = raw;
    let Some(hd) = state.hd.as_ref() else {
        state.hd_swallow_a = false;
        state.hd_swallow_b = false;
        return out;
    };
    if (hd.driver().curtain() == Curtain::Up && !hd.driver().mirrors()) || hd.busy() {
        state.hd_swallow_a = raw.a;
        state.hd_swallow_b = raw.b;
    }
    if state.hd_swallow_a {
        if raw.a {
            out.a = false;
        } else {
            state.hd_swallow_a = false;
        }
    }
    if state.hd_swallow_b {
        if raw.b {
            out.b = false;
        } else {
            state.hd_swallow_b = false;
        }
    }
    out
}

/// Runs `frames` frames, the ones of one window frame (at least one; a next frame is one), and
/// hands the audio of the first to `audio`. A breakpoint ends them early, and pauses the machine.
/// Each frame the machine renders is noted for the Routines tab. None is drawn in the 16:9 view
/// (only the one the window shows is: see [`draw_shown`]). Returns the frames run (a frame a
/// breakpoint stopped is not one).
fn run_frames(
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    symbols: Option<&Symbols>,
    live: Joypad,
    audio: &mut dyn AudioSink,
    frames: u32,
) -> anyhow::Result<u32> {
    let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
    let frames = if state.step_once { 1 } else { frames.max(1) };
    let mut null = NullAudio;
    let mut ran = 0;
    // Only the last frame of a batch is shown, and only the first one's sound is heard: the
    // others run without drawing their pixels, logging their render or resampling their sound.
    // A breakpoint stops a frame wherever it is, and the HD menu's frames behind its curtain are
    // few: both run every frame whole. At speed 1 the batch is the frames the clock owes (a phone
    // whose screen fell behind): each one's sound is heard, or the sound would starve.
    let every_sound = state.real_time;
    let fast_forward = frames > 1
        && !state.step_once
        && machine.breakpoints().is_empty()
        && !state.hd.as_ref().is_some_and(hd::Hd::busy);
    state.fast_forward = fast_forward;
    let logging = state.hd.is_some() || machine.line_log_enabled();
    // Whether the PPU may leave its pixels undrawn: the picture is drawn from the render log (the window frame starts
    // where its last picture left off, and nothing needs the pixels)
    let skip_pixels = state.continuous && may_skip_pixels(state, machine, session);
    for n in 0..frames {
        let started = Instant::now();
        let live = swallow_hd_buttons(state, live);
        // The turbo of the Controls page pulses a held A (and B) one machine frame at a time, here where the frame's
        // joypad is made, so a recording holds what the game saw. Only the Enhanced run has the page (Classic has no
        // HD layer and its joypad goes through untouched); the HD menus' keys are made from the raw joypad elsewhere.
        let live = match state.hd.as_ref() {
            Some(hd) => {
                let settings = crate::turbo::Settings::from_values(&hd.driver().options().pc);
                state.turbo.step(settings, live)
            }
            None => live,
        };
        // While the HD menu has the curtain, its presses are the frame's joypad (the game gets no
        // other buttons); otherwise the live joypad goes through.
        let (pad, events) = hd_frame(state, machine, session, live);
        // The last frame of the window frame is the one that is shown. The PPU draws its pixels for it unless the
        // picture is drawn from the log: then none is drawn, in a fast-forward's frames either. Nor in the frames of a
        // menu's presses behind the curtain: they run in one go while the picture on show stands still, and drawing
        // pixels nobody reads doubled that stop (a stutter at every opening and closing of a menu).
        let shown = n + 1 == frames;
        let hidden = state.hd.as_ref().is_some_and(hd::Hd::bursts)
            && may_skip_pixels(state, machine, session);
        let compose = !(skip_pixels || hidden) && (shown || !fast_forward);
        machine.set_compose_pixels(compose);
        if fast_forward {
            machine.set_line_log(logging && shown);
            machine.set_audio_resampling(n == 0 || every_sound);
        }
        let driven = Instant::now();
        state.frame_start = Some(FrameStart::before(machine.frame_count(), machine.wram()));
        let stopped = if n == 0 || every_sound {
            session.run(machine, pad, &events, audio, &stops)?
        } else {
            session.run(machine, pad, &events, &mut null, &stops)?
        };
        let ran_at = Instant::now();
        state.stages.driver += driven - started;
        state.stages.emulate += ran_at - driven;
        if let Stopped::Breakpoint { key } = stopped {
            breakpoint_stop(state, machine, symbols, key);
            break;
        }
        ran += 1;
        if state.saves.due(state.hd.is_some(), machine.wram()) {
            if let Err(error) = machine.flush_saves() {
                log::warn!("the cartridge's save was not handed over: {error}");
            }
            state.saves.write(state.hd.as_ref());
        }
        state.journal.frame(machine.wram(), machine.sram().unwrap_or_default());
        if shown {
            note_pixels(state, machine, compose);
        }
        note_render(&mut state.history, machine);
        let noted = Instant::now();
        state.stages.history += noted - ran_at;
        // The picture is drawn from the last frame, which starts from the state the one before
        // ended in, with the NPCs of the frame before that one: the earlier frames leave nothing
        // for the view to follow
        if n + 3 >= frames || !fast_forward {
            note_view(state, machine, Draw::Skip);
        }
        state.stages.hd += noted.elapsed();
    }
    // Back to the whole of every frame, for the other runs (a state load, a single step)
    machine.set_compose_pixels(true);
    if fast_forward {
        machine.set_audio_resampling(true);
    }
    Ok(ran)
}

/// The frames the PPU draws its pixels for after one the Enhanced picture refused (a mode of the screen it does not
/// draw): the pixels are the picture then, and a screen like that lasts.
const COMPOSE_HOLD: u32 = 120;

/// Whether the frames about to run may leave the PPU's pixels undrawn (`Machine::set_compose_pixels`). In Enhanced
/// mode the picture of every frame is drawn again from the render log, which the parity check shows equal to the PPU's,
/// and nothing else reads the pixels. The PPU draws them all the same
///
/// * in Classic, and where the picture is not the Enhanced one at a scale (the 4:3 and 16:9 views without it);
/// * while the log is off, or a frame the picture cannot be drawn from was seen lately (`compose_hold`);
/// * while a recording runs, a routine is verified against the original, a breakpoint is set, or a single frame is
///   stepped, and while a screenshot of the PPU's own frame is waiting: those read the frame as the PPU drew it;
/// * when the window frame does not start where the picture on show left off (a state loaded, a reset, a new machine,
///   the first frame: `WindowState::continuous`), which the caller checks. The frames of a menu's presses behind the
///   curtain need no such start: every one of them is followed by the view, the one shown with them.
///
/// The replays' verification (xtask) never leaves them undrawn: it runs the machine whole.
fn may_skip_pixels(state: &WindowState, machine: &Machine, session: &Session) -> bool {
    state.hd.is_some()
        && state.scaled.is_some()
        && state.compose_hold == 0
        && !state.step_once
        && state.shot != Some(screenshot::Kind::Frame)
        && machine.line_log_enabled()
        && machine.breakpoints().is_empty()
        && !session.is_recording()
        && !any_verify(machine)
}

/// Whether the Enhanced picture can draw `log`: a complete frame in the modes of the game (0, 1 and 7), not hi-res or
/// interlaced. A frame that fails this is refused by the renderer (`ssd_hd::Unsupported`).
fn drawable(log: Option<&ssd_oracle::FrameLog>) -> bool {
    let Some(log) = log else { return false };
    log.complete
        && !log.h_hi_res
        && !log.v_hi_res
        && log.entries.iter().all(|entry| {
            let regs = &entry.regs;
            !(regs.interlaced || regs.pseudo_h_hi_res || regs.pseudo_obj_hi_res)
                && matches!(regs.bg_mode, 0 | 1 | 7)
        })
}

/// Notes what the frame shown left in the PPU's buffer: whether it is the frame (`composed`), and, when it is not and
/// the Enhanced picture cannot draw the frame, that the window keeps its last picture for this one frame and that the
/// PPU draws its pixels from now on for a while.
fn note_pixels(state: &mut WindowState, machine: &Machine, composed: bool) {
    state.ppu_stale = !composed;
    let drawable = drawable(machine.frame_log());
    state.held_picture = !composed && !drawable;
    state.compose_hold = if drawable { state.compose_hold.saturating_sub(1) } else { COMPOSE_HOLD };
}

/// A scaled picture may be reused only when the last one is current and nothing needs this exact frame.
fn may_keep_picture(state: &WindowState, machine: &Machine) -> bool {
    state.scaled.is_some()
        && state.continuous
        && !state.step_once
        && state.shot.is_none()
        && machine.breakpoints().is_empty()
}

/// Draws the last frame run to its end and returns its menu. The window uses the same list
/// to decide whether to paint the game or the menu's backdrop.
fn draw_shown(state: &mut WindowState, machine: &Machine) -> Option<ssd_menus::DrawList> {
    let drawn = Instant::now();
    let scene = state.hd.as_ref().and_then(|hd| hd.scene(machine.wram()));
    // A menu that replaces the game paints its own backdrop, even during its presses. Keep the hidden texture
    // for sizing while run_frames follows the map. The first uncovered frame still draws now.
    if state.covered
        && may_keep_picture(state, machine)
        && scene.as_ref().is_some_and(|list| !list.over_game())
        && state.hd.as_ref().is_some_and(|hd| hd.driver().curtain() == Curtain::Up)
        && let Some((frame, _)) = state.hd_view.as_mut()
    {
        *frame = machine.frame_count();
    } else {
        // A picture drawn a frame late is right only when it follows the one on show (not after a state load)
        let draw = if state.fast_forward && state.continuous && !state.covered {
            Draw::Later
        } else if drawn_next(state, machine) {
            Draw::Next
        } else {
            Draw::Again
        };
        note_view(state, machine, draw);
    }
    state.covered = state.hd.as_ref().is_some_and(|hd| hd.covers(machine.wram()));
    state.stages.hd += drawn.elapsed();
    scene
}

/// Whether the picture of the frame just run is drawn while the next window frame runs and shown then (Latency
/// Smooth). Not when it must be shown now: the picture on show was not that of the frame before (the first frame, a
/// load, a reset), a single frame is stepped, a screenshot is waiting (the picture and the state beside it are one
/// frame), a breakpoint is set, or a menu has the field (its curtain, a press under way): those draw the frame and
/// show it at once. So does the first frame after an HD screen that hid the original's windows (`covered`): the picture
/// on show still has them, and nothing hides them any more.
fn drawn_next(state: &WindowState, machine: &Machine) -> bool {
    state.video.smooth
        && !state.covered
        && may_keep_picture(state, machine)
        && state.hd.as_ref().is_some_and(|hd| hd.field_free() && !hd.covers(machine.wram()))
}

/// A window frame that runs no frame (paused) shows the picture of the last frame run, which Latency Smooth may still be
/// drawing: waits for it. A picture of a machine that moved since (a state loaded) is dropped.
fn settle_draw(state: &mut WindowState, machine: &Machine) {
    let Some(hd) = state.hd.as_mut().filter(|hd| hd.drawing()) else { return };
    if let Some(shared) = hd.finish_drawing()
        && current_hd_view(state.hd_view.as_ref(), machine).is_some()
    {
        hd.note_field_picture(&shared);
        state.hd_view = Some((machine.frame_count(), shared));
    }
}

/// Runs the frames of one window frame while the machine runs: `frames` of them, or as many as the
/// HD menu's choice takes behind its curtain, and hands their audio to the device (of a choice's frames, as
/// much as the window frame lasts: see [`audio::Audio::hide_the_rest`]). The 16:9 view is drawn for the last one only. Returns the frame count and the menu drawn over it.
fn window_frames(
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    env: &Env<'_>,
    pad: Joypad,
    audio: &mut audio::Audio,
    frames: u32,
) -> anyhow::Result<(u32, Option<ssd_menus::DrawList>)> {
    if !state.replay_over_logged && session.playback_over(machine) {
        log::info!("the replay is over: all buttons released");
        state.replay_over_logged = true;
    }
    let symbols = env.symbols();
    // The Audio page's volume and output, as the menu holds them now: they shape the samples sent to the device only.
    if let Some(hd) = state.hd.as_ref() {
        audio.set_settings(AudioSettings::from_values(&hd.driver().options().pc));
    }
    // A choice of the HD menu runs its presses behind the curtain (and for non-Talk/Look lifted
    // flows such as Fly, Land, Use, and battle auto-pick): as many frames as it takes, in one go,
    // without waiting for the clock or drawing them. Once Talk or Look lifts the curtain onto the
    // original's command window (`Until::Taken`), return to 1x paced frames so waiting or retrying
    // never bursts or starves audio.
    let burst = if state.hd.as_ref().is_some_and(hd::Hd::bursts) { HD_BURST } else { 1 };
    // A return from Cards can take more than a hundred hidden frames. At normal speed
    // leave time for the window and sound between batches of the menu's presses.
    let budget = (burst > 1
        && state.real_time
        && state.covered
        && state.hd.as_ref().is_some_and(|hd| hd.driver().curtain() == Curtain::Up))
    .then(|| Duration::from_secs_f64(1.0 / machine.target_fps()));
    let mut frames_run = 0_u32;
    // The picture on show is that of the frame the machine is at (nothing moved it since): only then are the frames
    // that follow drawn from where it left off
    let started = current_hd_view(state.hd_view.as_ref(), machine).is_some();
    state.continuous = started;
    let mut rounds = 0_u32;
    for round in 0..burst {
        if round > 0 && !state.hd.as_ref().is_some_and(hd::Hd::bursts) {
            break;
        }
        // Always run the first round. Estimate the next one from the rounds just run.
        if round > 0
            && budget.is_some_and(|period| {
                let spent = state.stages.frames();
                spent + spent / round >= period
            })
        {
            break;
        }
        // (the title's music, on the way to a save, would be heard in pieces)
        let sink: &mut dyn AudioSink =
            if state.hd.as_ref().is_some_and(Hd::loading) { &mut NullAudio } else { &mut *audio };
        frames_run += run_frames(state, machine, session, symbols, pad, sink, frames)?;
        if round == 0 && burst > 1 {
            audio.hide_the_rest();
        }
        // (the frames of a menu's press, behind its curtain, run from where the first left off)
        state.continuous = false;
        rounds += 1;
    }
    // A covered picture still serves for sizing after several rounds. The first
    // uncovered picture is drawn immediately, never a frame late.
    state.continuous = started && (rounds == 1 || state.covered);
    let scene = draw_shown(state, machine);
    // The track of the moment's theme, if the game asks for one.
    audio.set_theme(ssd_game::mods::music::playing(machine.wram()));
    audio.end_frame();
    state.step_once = false;
    Ok((frames_run, scene))
}

/// The Enhanced picture of the frame just run (`--hd-scale`) when the 16:9 view of the frame is
/// missing, unless a verification shows its two Classic ones.
fn fallback_picture(
    state: &WindowState,
    machine: &mut Machine,
    enhanced: Option<&mut Enhanced>,
    verifying: bool,
) -> Option<HdFrame> {
    let hd_view = current_hd_view(state.hd_view.as_ref(), machine);
    match enhanced {
        Some(enhanced) if !verifying && hd_view.is_none() => {
            enhanced.picture(machine, state.frame_start.as_ref())
        }
        _ => None,
    }
}

/// The pictures the window shows, with the aspect of the overlays drawn over this frame.
/// A map or flight already occupies the full width in Fill, so its labels keep their positions.
fn game_views<'a>(
    hd_view: Option<&'a (u64, ssd_hd::world::SharedHd)>,
    view: Option<&'a (u64, WideFrame)>,
    machine: &'a Machine,
    picture: Option<&'a HdFrame>,
    verify: Option<&'a LockstepRun>,
    video: VideoSettings,
) -> (Vec<GameView<'a>>, Aspect) {
    if let Some(run) = verify {
        return (
            vec![
                GameView::classic(&run.machine_a().frame()),
                GameView::classic(&run.machine_b().frame()),
            ],
            Aspect::Original,
        );
    }
    let (mut game, window) = if let Some(shared) = current_hd_view(hd_view, machine) {
        let picture = &shared.picture.picture;
        let game = GameView::enhanced(picture, &machine.frame(), video.linear());
        let window = shared.picture.bordered.then_some((picture.logical.x, picture.logical.width));
        (game.with_serial(shared.serial), window)
    } else if let Some(picture) = picture {
        (GameView::enhanced(picture, &machine.frame(), video.linear()), Some((0, picture.width)))
    } else {
        let view = current_view(view, machine);
        let game = GameView::classic(&game_frame(view, machine));
        let window = match view {
            Some(wide) if wide.bordered() => {
                Some((wide.logical.x as u32, wide.logical.width as u32))
            }
            Some(_) => None,
            None => Some((0, game.width)),
        };
        (game, window)
    };
    let mut aspect = video.aspect;
    if aspect == Aspect::Fill {
        game.fill = Some(fill_uv(game.width, window));
        if window.is_none() {
            aspect = Aspect::Wide;
        }
    }
    (vec![game], aspect)
}

/// Draw the full texture for maps and flights, or just its original window for a picture with
/// black sides. Either way the canvas can reuse the renderer's texture.
fn fill_uv(width: u32, window: Option<(u32, u32)>) -> egui::Rect {
    let (x, span) = window.unwrap_or((0, width));
    let width = width.max(1) as f32;
    egui::Rect::from_min_max(
        egui::pos2(x as f32 / width, 0.0),
        egui::pos2((x + span) as f32 / width, 1.0),
    )
}

/// The pictures of the window with the last pass of the Video page: the 4:3 crop, the scanlines and the CRT filter
/// over the one picture of the game (a verification's two pictures are shown as they are). With nothing on, the
/// pictures are the renderer's own.
fn shape_views<'a>(
    views: Vec<GameView<'a>>,
    shape: filter::Shape,
    buffer: &'a mut filter::Buffer,
) -> Vec<GameView<'a>> {
    match <[GameView<'a>; 1]>::try_from(views) {
        Ok([one]) => vec![filter::shape(one, shape, buffer)],
        Err(views) => views,
    }
}

// --- replays ---------------------------------------------------------------------------------

/// The name of a file without its extension, for the lists and the notices.
fn stem(path: &Path) -> String {
    path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

/// A new recording's file: `recording-<seconds since 1970>.ssdreplay` in the replays directory.
fn recording_path() -> PathBuf {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    PathBuf::from(REPLAYS_DIR).join(format!("recording-{secs}.ssdreplay"))
}

/// Rescans the replay files and the divergence reports.
fn refresh_replays(state: &mut WindowState, env: &Env<'_>) {
    let crc = ssd_rom::crc32(env.rom);
    state.panel.replays.refresh(crc, &env.divergence_dir());
}

/// Puts `next` in place of `session`, finishing the old one (its recording is written).
fn replace_session(session: &mut Session, next: Session) {
    let old = std::mem::take(session);
    if let Err(error) = old.finish(Ok(())) {
        log::warn!("{error:#}");
    }
    *session = next;
}

/// A recording's session and its machine at power-on, without hooks.
fn start_recording(path: &Path, rom: &[u8]) -> anyhow::Result<(Session, Machine)> {
    let mut next = Session::new(None, Some(path), rom)?;
    let machine = fresh_machine(rom, &mut next, HooksArg::Original, None)?;
    Ok((next, machine))
}

/// A replay's session and its machine at power-on, with the hook mode `mode` installed.
fn start_playback(
    path: &Path,
    rom: &[u8],
    mode: HooksArg,
    switch: Option<&HookSwitch>,
) -> anyhow::Result<(Session, Machine)> {
    let mut next = Session::new(Some(path), None, rom)?;
    let machine = fresh_machine(rom, &mut next, mode, switch)?;
    Ok((next, machine))
}

/// A verification run of a replay, and the replay's frames.
fn start_verification(
    path: &Path,
    rom: &[u8],
    switch: &HookSwitch,
) -> anyhow::Result<(LockstepRun, u64)> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let replay = Replay::from_bytes(&bytes, ssd_rom::crc32(rom), CORE_VERSION)?;
    let frames = replay.frames();
    let config = switch.lockstep_config()?;
    let run =
        LockstepRun::new(rom.to_vec(), Arc::new(replay), &config, Some(switch.symbols().as_ref()))?;
    Ok((run, frames))
}

fn replay_action(
    action: ReplayAction,
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    env: &mut Env<'_>,
) {
    state.panel.replays.notice = None;
    match action {
        ReplayAction::Record => record(state, machine, session, env),
        ReplayAction::StopRecording => stop_recording(state, machine, session, env),
        ReplayAction::Refresh => refresh_replays(state, env),
        ReplayAction::StopPlayback => stop_playback(state, session),
        ReplayAction::Play(row) => play(row, state, machine, session, env),
        ReplayAction::Verify(row) => verify_start(row, state, session, env),
        ReplayAction::TogglePauseVerify => {
            if let Some(run) = state.panel.replays.verification.as_mut() {
                run.paused = !run.paused;
            }
        }
        ReplayAction::StopVerify => stop_verify(state, env),
        ReplayAction::Reproduce(row) => reproduce_report(row, state, env),
        ReplayAction::OpenState(row) => open_state(row, state, machine),
    }
}

/// Starts a recording: the machine restarts at power-on with the original code. Refused while a
/// recording or a verification runs, or with WRAM freezes set.
fn record(state: &mut WindowState, machine: &mut Machine, session: &mut Session, env: &Env<'_>) {
    let refusal = replays::refuse_recording(
        session.is_recording(),
        env.verify.is_some(),
        !machine.freezes().is_empty(),
    );
    if let Some(reason) = refusal {
        state.panel.replays.notice = Some(reason.to_owned());
        return;
    }
    begin_recording(state, machine, session, env.rom, &recording_path());
}

/// Starts the recording at `path` from power-on. The old machine's SRAM is saved first: the new
/// machine loads the same save file.
fn begin_recording(
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    rom: &[u8],
    path: &Path,
) {
    keep_means(state, machine);
    save_sram(machine);
    match start_recording(path, rom) {
        Ok((next, fresh)) => {
            replace_session(session, next);
            *machine = fresh;
            state.sound_stale = true;
            follow_touch_scene(state, machine);
            after_table_change(state, machine);
            state.controls.set_hooks(HooksArg::Original);
            state.controls.paused = false;
            state.panel.replays.recording = Some(stem(path));
            state.panel.replays.playing = None;
            state.panel.debug.push_log("replay", "recording from power-on");
            sync_breakpoints(machine, &state.panel.debug, true);
        }
        Err(error) => state.panel.replays.notice = Some(format!("Cannot record: {error:#}")),
    }
}

/// "Load game" of the Options, once a slot was chosen and confirmed: the cartridge's save is written, the machine starts
/// again at power-on with it, and the HD menu goes the title's way to the slot (`Hd::load_slot`), so that the original loads
/// the save as it does from the title. A replay's machine is left alone: the player reads why.
fn load_game(state: &mut WindowState, machine: &mut Machine, session: &mut Session, env: &Env<'_>) {
    let Some(slot) = state.hd.as_mut().and_then(Hd::take_load_request) else { return };
    let refuse = |state: &mut WindowState, note| {
        if let Some(hd) = state.hd.as_mut() {
            hd.show_note(note);
        }
    };
    if session.is_active() || env.verify.is_some() {
        return refuse(state, crate::hd::REPLAY_LOAD_NOTE);
    }
    keep_means(state, machine);
    // Before the new machine is built, which reads the same save file, as in `begin_recording`.
    if let Err(error) = flush_saves(machine) {
        log::warn!("the game was not loaded: its save file could not be written first: {error:#}");
        return refuse(state, crate::hd::UNSAVED_LOAD_NOTE);
    }
    let mut fresh = match fresh_machine(env.rom, session, state.controls.hooks, env.switch) {
        Ok(fresh) => fresh,
        Err(error) => {
            log::warn!("the game was not loaded: {error:#}");
            return;
        }
    };
    if let Some(switch) = env.switch.filter(|_| state.controls.hooks_mixed)
        && let Err(error) = switch.apply_modes(&mut fresh, &routine_modes(machine))
    {
        log::warn!("keeping the routines' modes failed: {error:#}");
    }
    if let Err(error) = fresh.set_freezes(state.panel.memory.active_freezes()) {
        log::warn!("keeping the freezes failed: {error}");
    }
    *machine = fresh;
    state.sound_stale = true;
    follow_touch_scene(state, machine);
    after_table_change(state, machine);
    state.controls.paused = false;
    (state.hd_view, state.view) = (None, None);
    sync_breakpoints(machine, &state.panel.debug, false);
    if let Some(hd) = state.hd.as_mut() {
        hd.load_slot(slot);
    }
    log::info!("loading the game of slot {}", u32::from(slot) + 1);
}

/// Ends the playback: the machine goes on with the live buttons (a recording goes on with them
/// too). Loading and freezes follow the session from then on.
fn stop_playback(state: &mut WindowState, session: &mut Session) {
    if !session.is_playing() {
        return;
    }
    session.stop_playback();
    state.panel.replays.playing = None;
    state.replay_over_logged = false;
    state.panel.debug.push_log("replay", "playback stopped");
}

/// Ends the recording, writing its file, and carries on with the machine as it is.
fn stop_recording(
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    env: &Env<'_>,
) {
    let Some(name) = state.panel.replays.recording.take() else { return };
    let finished = std::mem::take(session).finish(Ok(()));
    state.panel.replays.notice = Some(match finished {
        Ok(()) => format!("Saved {name}.ssdreplay."),
        Err(error) => format!("Saving {name} failed: {error:#}"),
    });
    sync_breakpoints(machine, &state.panel.debug, false);
    refresh_replays(state, env);
}

/// Plays a replay from its power-on, with the hook mode the panel has.
fn play(
    row: usize,
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    env: &Env<'_>,
) {
    if session.is_recording() {
        state.panel.replays.notice = Some("Stop the recording first.".to_owned());
        return;
    }
    if env.verify.is_some() {
        state.panel.replays.notice = Some("Stop the verification first.".to_owned());
        return;
    }
    let Some(entry) = state.panel.replays.replays.get(row).cloned() else { return };
    if let Err(reason) = &entry.frames {
        state.panel.replays.notice = Some(format!("{}: {reason}", entry.name));
        return;
    }
    keep_means(state, machine);
    // Before the new machine is built: the old machine's SRAM is saved first, as in `record`.
    save_sram(machine);
    match start_playback(&entry.path, env.rom, state.controls.hooks, env.switch) {
        Ok((next, mut fresh)) => {
            // A new machine has neither the routines' own modes nor the freezes: the ones the
            // panel shows are given to it, so the panel and the machine agree.
            if let Some(switch) = env.switch.filter(|_| state.controls.hooks_mixed)
                && let Err(error) = switch.apply_modes(&mut fresh, &routine_modes(machine))
            {
                log::warn!("keeping the routines' modes failed: {error:#}");
            }
            if let Err(error) = fresh.set_freezes(state.panel.memory.active_freezes()) {
                log::warn!("keeping the freezes failed: {error}");
            }
            replace_session(session, next);
            *machine = fresh;
            state.sound_stale = true;
            follow_touch_scene(state, machine);
            after_table_change(state, machine);
            state.controls.paused = false;
            state.panel.debug.clear_banner();
            state.panel.debug.push_log("replay", format!("playing {}", entry.name));
            state.panel.replays.playing = Some(entry.name.clone());
            state.replay_over_logged = false;
            sync_breakpoints(machine, &state.panel.debug, false);
        }
        Err(error) => {
            state.panel.replays.notice = Some(format!("Cannot play {}: {error:#}", entry.name));
        }
    }
}

/// Starts verifying a replay, with the Rust routines of the symbols file.
fn verify_start(row: usize, state: &mut WindowState, session: &Session, env: &mut Env<'_>) {
    if session.is_recording() {
        state.panel.replays.notice = Some("Stop the recording first.".to_owned());
        return;
    }
    if env.verify.is_some() {
        state.panel.replays.notice = Some("A verification is already running.".to_owned());
        return;
    }
    let Some(switch) = env.switch else {
        let note = "The symbols file could not be read: there is nothing to check against.";
        state.panel.replays.notice = Some(note.to_owned());
        return;
    };
    let Some(entry) = state.panel.replays.replays.get(row).cloned() else { return };
    match start_verification(&entry.path, env.rom, switch) {
        Ok((run, frames)) => {
            let report = run.report();
            state.panel.replays.verification = Some(Verification::new(entry.name, frames, report));
            env.verify = Some(run);
        }
        Err(error) => {
            state.panel.replays.notice = Some(format!("Cannot verify {}: {error:#}", entry.name));
        }
    }
}

/// Runs a verification for up to [`VERIFY_SLICE`] (at least one step), unless it is paused, and
/// records how it ends. A divergence is saved as a report. Returns whether the run ended.
fn verify_tick(state: &mut WindowState, env: &mut Env<'_>) -> bool {
    let paused = state.panel.replays.verification.as_ref().is_none_or(|run| run.paused);
    let dir = env.divergence_dir();
    let name = state.panel.replays.verification.as_ref().map(|run| run.name.clone());
    let Some(run) = env.verify.as_mut() else { return false };
    if paused {
        return false;
    }
    let name = name.unwrap_or_default();
    let started = Instant::now();
    let mut finished = None;
    loop {
        match run.next_within(1) {
            Ok(Some(LockstepStep::Diverged(divergence))) => {
                let event = run.report().events;
                let note = match replays::save_lockstep_report(
                    &dir,
                    &name,
                    event,
                    &divergence,
                    run.machine_b(),
                ) {
                    Ok(path) => format!("Divergence saved: {}", path.display()),
                    Err(error) => format!("The divergence could not be saved: {error}"),
                };
                finished = Some((Outcome::Diverged { event }, Some(note)));
                break;
            }
            Ok(Some(_)) => {}
            Ok(None) => {
                finished = Some((replays::outcome_of(&run.report()), None));
                break;
            }
            Err(error) => {
                let frame = run.machine_a().frame_count();
                let note = format!("The verification failed: {error}");
                finished = Some((Outcome::Stopped { frame }, Some(note)));
                break;
            }
        }
        if started.elapsed() >= VERIFY_SLICE {
            break;
        }
    }
    let report = run.report();
    if let Some(view) = state.panel.replays.verification.as_mut() {
        view.report = report;
    }
    let Some((outcome, note)) = finished else { return false };
    env.verify = None;
    state.panel.replays.finished(outcome);
    if note.is_some() {
        state.panel.replays.notice = note;
    }
    true
}

/// Stops the verification run where it is; its report stays on the panel.
fn stop_verify(state: &mut WindowState, env: &mut Env<'_>) {
    let Some(run) = env.verify.take() else { return };
    let frame = run.machine_a().frame_count();
    state.panel.replays.finished(Outcome::Stopped { frame });
}

/// Runs a routine's divergence report again in-process; the verdict goes on its row.
fn reproduce_report(row: usize, state: &mut WindowState, env: &Env<'_>) {
    let Some(report) = state.panel.replays.reports.get(row).cloned() else { return };
    let Some(header) = report.header.clone() else {
        let note = "A replay check has no routine to run again: use Open state.";
        state.panel.replays.notice = Some(note.to_owned());
        return;
    };
    let Some(switch) = env.switch else {
        let note = "The symbols file could not be read: there is no routine to run.";
        state.panel.replays.notice = Some(note.to_owned());
        return;
    };
    let verdict = match reproduce_text(&report.state, &header, env.rom, switch) {
        Ok(text) => text,
        Err(error) => format!("Cannot run it: {error:#}"),
    };
    if let Some(entry) = state.panel.replays.reports.get_mut(row) {
        entry.verdict = Some(verdict);
    }
}

/// What running the report's call again says, in a line.
fn reproduce_text(
    state_path: &Path,
    header: &ReproHeader,
    rom: &[u8],
    switch: &HookSwitch,
) -> anyhow::Result<String> {
    let state =
        std::fs::read(state_path).with_context(|| format!("reading {}", state_path.display()))?;
    let table = switch.resolver_table()?;
    let resolve = |name: &str| table.entries().find(|entry| entry.name == name).cloned();
    let symbols = Some(Arc::clone(switch.symbols()));
    let verdict = repro::reproduce(rom, &state, header, &resolve, symbols)?;
    Ok(match verdict {
        repro::Verdict::Matches { frame, cost_warning: None } => {
            format!("Matches the original at frame {frame}.")
        }
        repro::Verdict::Matches { frame, cost_warning: Some(warning) } => {
            format!("Matches at frame {frame}; {warning}.")
        }
        repro::Verdict::Diverges(divergence) => {
            let differences = divergence.differences.len() + divergence.truncated;
            format!("Still diverges: {differences} differences.")
        }
        repro::Verdict::Unreproducible(reason) => format!("Cannot reproduce: {reason}"),
    })
}

/// Loads the state of a report into the machine, paused there.
fn open_state(row: usize, state: &mut WindowState, machine: &mut Machine) {
    if !state.controls.load_allowed {
        let note = "Loading a state waits for a replay to end, and is off while recording.";
        state.panel.replays.notice = Some(note.to_owned());
        return;
    }
    let Some(report) = state.panel.replays.reports.get(row).cloned() else { return };
    let loaded = std::fs::read(&report.state)
        .with_context(|| format!("reading {}", report.state.display()))
        .and_then(|bytes| machine.load_state(&bytes).map_err(anyhow::Error::from));
    match loaded {
        Ok(()) => {
            state.controls.paused = true;
            if let Some(hd) = state.hd.as_mut() {
                hd.reset();
                // A report's state has no picture beside it: the one of the scene before must not stay
                hd.load_field(None);
            }
            rebase_picture(state, machine);
            state.sound_stale = true;
            state.panel.debug.banner = Some(Banner {
                label: "Opened".to_owned(),
                title: stem(&report.state),
                detail: "The machine is paused on the state of the report.".to_owned(),
            });
            state.panel.debug.push_log("state", format!("opened {}", stem(&report.state)));
        }
        Err(error) => {
            state.panel.replays.notice = Some(format!("Cannot open the state: {error:#}"));
        }
    }
}

/// Runs the windowed loop: the window, its event loop and the frame loop of [`run_windowed`],
/// until the player quits.
/// The pose variants' conditions a frame started with: read from the work RAM before the frame ran, which is what its
/// picture shows ([`ssd_hd::Conditions`]), for [`Enhanced::picture`], drawn after the frame. (The 16:9 view carries
/// them over itself, `ssd_hd::world::WideRun`.)
#[derive(Debug, Clone, Copy)]
struct FrameStart {
    /// The frame count once the frame has run.
    frame: u64,
    conditions: ssd_hd::Conditions,
}

impl FrameStart {
    /// What the frame about to run starts with: the machine is at frame `frame_count` with the work RAM `wram`.
    fn before(frame_count: u64, wram: &[u8]) -> Self {
        Self { frame: frame_count + 1, conditions: ssd_hd::Conditions::of_work_ram(wram) }
    }

    /// The conditions of the picture of the machine at frame `frame_count`: those noted before that frame, else (nothing
    /// noted, or a state was loaded since) those of its work RAM `wram` as it is.
    fn conditions(started: Option<&Self>, frame_count: u64, wram: &[u8]) -> ssd_hd::Conditions {
        match started {
            Some(started) if started.frame == frame_count => started.conditions,
            _ => ssd_hd::Conditions::of_work_ram(wram),
        }
    }
}

/// The Enhanced picture of a run (`--hd-scale`): the renderer that draws it, and whether a frame it
/// refused has been reported.
struct Enhanced {
    renderer: ssd_hd::Renderer,
    options: HdOptions,
    refused: bool,
}

impl Enhanced {
    fn new(options: HdOptions, rom: &[u8]) -> Self {
        let mut renderer = ssd_hd::Renderer::new();
        renderer.set_art(hd_art::pack(rom));
        renderer.set_stills(hd_art::stills());
        renderer.set_font(hd_art::font(rom));
        Self { renderer, options, refused: false }
    }

    /// The Enhanced picture of the machine's last frame, or `None` when there is none to draw: the
    /// PPU's render log is switched on when it is off (its frames are logged from then on), and a
    /// frame the renderer refuses is reported once. The Classic picture is shown instead.
    ///
    /// `started` is what was noted before that frame ran ([`FrameStart`]).
    fn picture(&mut self, machine: &mut Machine, started: Option<&FrameStart>) -> Option<HdFrame> {
        if machine.frame_log().is_none() {
            machine.set_line_log(true);
            return None;
        }
        let conditions = FrameStart::conditions(started, machine.frame_count(), machine.wram());
        self.renderer.set_conditions(conditions);
        let log = machine.frame_log()?;
        match self.renderer.render_hd(log, self.options) {
            Ok(picture) => Some(picture),
            Err(reason) => {
                if !self.refused {
                    log::warn!(
                        "the Enhanced picture is not drawn ({reason}): the Classic one is shown"
                    );
                    self.refused = true;
                }
                None
            }
        }
    }
}

/// The longest a window frame spends emulating, when the machine cannot keep up with the speed:
/// the frames it is behind by are run in one go (one picture, one pass of the interface, one
/// present for all of them) up to this long, so a fast-forward the machine cannot keep up with
/// still runs flat out instead of paying for every picture.
const BATCH_TIME: Duration = Duration::from_millis(50);
/// The most frames a window frame runs.
const MAX_BATCH: u32 = 64;
/// The most frames a window frame runs at speed 1 to keep up with the clock when the screen is slower than the game
/// (a phone's adaptive refresh rate drops to 24 Hz or so while nothing touches it, and the present waits for it): the
/// game and its sound keep their time, and only the picture is less smooth.
const CATCH_UP: u32 = 4;

/// The clock of the frame loop: how many frames a window frame runs, and when the next one starts.
///
/// At speed 1 a window frame runs one frame and the clock is one frame long (and the frames it is behind by, up to
/// [`CATCH_UP`], when the screen is slower than the game). At speed N it runs N
/// frames of a clock that is still one display refresh long, and more when it is behind (the
/// frames it owes, as many as [`BATCH_TIME`] holds at the cost a frame has had lately): the speed is
/// the machine's to give, never the picture's.
struct Pacer {
    /// One display refresh: a frame of the game at speed 1.
    frame_time: Duration,
    /// When the next window frame starts.
    next: Instant,
    /// What a frame cost lately (emulation and the upkeep of its picture), smoothed.
    cost: Duration,
}

impl Pacer {
    fn new(frame_time: Duration) -> Self {
        Self { frame_time, next: Instant::now(), cost: Duration::from_millis(2) }
    }

    /// The frames to run in the window frame that starts at `now`, at `speed`.
    fn frames(&self, speed: u32, now: Instant) -> u32 {
        if speed <= 1 {
            let owed = now.saturating_duration_since(self.next).as_secs_f64()
                / self.frame_time.as_secs_f64();
            return (1 + owed as u32).min(CATCH_UP);
        }
        let period = self.frame_time.as_secs_f64() / f64::from(speed);
        let owed = (now.saturating_duration_since(self.next).as_secs_f64() / period) as u32;
        let fits = (BATCH_TIME.as_secs_f64() / self.cost.as_secs_f64().max(1e-5)) as u32;
        (speed.saturating_add(owed)).min(fits.max(speed)).min(MAX_BATCH.max(speed))
    }

    /// Notes that `frames` frames took `time` to run (emulation and the picture's upkeep).
    fn note_cost(&mut self, frames: u32, time: Duration) {
        if frames > 0 {
            let each = time / frames;
            self.cost = (self.cost * 3 + each) / 4;
        }
    }

    /// Ends a window frame that asked for `requested` frames (0: it ran none) at `speed`: waits for
    /// the next one's time. A verification keeps no pace, and a clock that fell far behind (a window
    /// drag, a breakpoint, a machine too slow) starts over.
    fn wait(&mut self, speed: u32, requested: u32, verifying: bool) {
        if verifying {
            self.next = Instant::now();
            return;
        }
        self.next += if requested == 0 {
            self.frame_time
        } else {
            self.frame_time * requested / speed.max(1)
        };
        let now = Instant::now();
        if self.next > now {
            std::thread::sleep(self.next - now);
        } else if now - self.next > self.frame_time * 5 {
            self.next = now;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn windowed_loop(
    machine: &mut Machine,
    rom: &[u8],
    session: &mut Session,
    mode: HooksArg,
    switch: Option<&HookSwitch>,
    layer: Option<Hd>,
    enhanced: Option<HdOptions>,
    start: Start,
) -> anyhow::Result<()> {
    let sdl = sdl3::init()?;
    let video_subsystem = sdl.video()?;
    let mut input = InputState::default();
    let mut env = Env { rom, switch, verify: None };
    let mut enhanced = enhanced.map(|options| Enhanced::new(options, rom));
    if enhanced.is_some() {
        machine.set_line_log(true);
    }
    let mut state = WindowState::new(Controls::new(
        mode,
        HooksSwitch::Allowed,
        !session.is_active(),
        !session.is_active(),
    ));
    state.hd = layer;
    state.scaled = enhanced.as_ref().map(|enhanced| enhanced.options);
    (state.video, state.video_saved) = (start.shown, start.saved);
    state.auto_scale = (cfg!(target_os = "android") && !start.scale_chosen && enhanced.is_some())
        .then(AutoScale::default);
    let settings_file = crate::options::read_settings().unwrap_or_default();
    state.bindings = Bindings::from_values(&settings_file);
    // The touch controls (M9). SDL turns a touch into mouse events too; the controls take the fingers themselves, so the
    // interface under them (the debug panel's pill) does not also click.
    let touch_on = touch::wanted();
    if touch_on {
        sdl3::hint::set("SDL_TOUCH_MOUSE_EVENTS", "0");
    }
    #[cfg(target_os = "android")]
    let opening = sdl.event()?.add_event_watch(crate::android_lifecycle::startup_event);
    let mut shown = (state.controls.speed, state.controls.slot);
    let mut video = video::Video::new(&video_subsystem, &window_title(shown.0, shown.1))?;
    #[cfg(target_os = "android")]
    drop(opening);
    // Take the state only once the window is ready. A second kill while waiting must keep it.
    #[cfg(target_os = "android")]
    let mut discard_on_play = false;
    #[cfg(target_os = "android")]
    if paths::persists() && !session.is_active() {
        use crate::android_lifecycle::Kept;
        let kept = read_session(&crate::android_lifecycle::path());
        let restored = crate::android_lifecycle::restore(machine, state.hd.as_mut());
        discard_on_play = restored == Kept::Loaded;
        if let Some(hd) = state.hd.as_mut() {
            match restored {
                Kept::Loaded => {
                    hd.reset();
                    if let Some(kept) = &kept
                        && let Err(e) = hd.restore_session(kept, machine)
                    {
                        log::warn!(
                            "the bag and the cheats of the background state were not restored: {e:#}"
                        );
                    }
                    rebase_picture(&mut state, machine);
                }
                Kept::Refused { other_data: true } => hd.show_note(crate::hd::KEPT_STATE_NOTE),
                Kept::Refused { other_data: false } | Kept::None => {}
            }
        }
    }
    refresh_controls(&mut state, session, machine, &env);
    refresh_replays(&mut state, &env);
    state.touch = Touch::new(
        touch_on,
        touch::settings::Settings::from_values(&settings_file),
        video.screen_points(),
    );
    if touch_on && let Some(hd) = &mut state.hd {
        crate::options::video::remember_portrait(hd.pc_options_mut());
        state.orient_video(touch::settings::Orient::Landscape);
    }
    // Set while the touch MENU, not the player, paused the game: only then does Resume unpause.
    let mut touch_paused = false;
    video.set_fullscreen(state.video.fullscreen);
    video.set_vsync(state.video.vsync);
    let mut shape_buffer = filter::Buffer::default();
    let mut ui_input = InputAdapter::default();
    let mut hd_previous = Joypad::default();
    // The pad as the touch MENU's windows last saw it (their keys are the presses since).
    let mut touch_previous = Joypad::default();
    let mut actions: Vec<PanelAction> = Vec::new();
    let mut fps = FpsCounter::default();
    let mut events = sdl.event_pump()?;
    // Keyboard keeps working without gamepad support. Opened pads are kept alive here; SDL also
    // announces the pads already connected at start-up as `GamepadAdded` events.
    let gamepad_subsystem =
        sdl.gamepad().inspect_err(|e| log::warn!("gamepad support unavailable: {e}")).ok();
    let mut gamepads: Vec<Gamepad> = Vec::new();

    // The first Enhanced launch asks for the language of the text, in this window, before the first frame.
    if let Some(hd) = state.hd.as_mut()
        && crate::language_pick::needed(true, &settings_file)
    {
        let pads = (gamepad_subsystem.as_ref(), &mut gamepads);
        let Some(language) =
            crate::language_pick::run(&mut video, &mut events, &mut ui_input, pads)?
        else {
            return Ok(());
        };
        let values = hd.pc_options_mut();
        language.store(values);
        let values = values.clone();
        hd.follow_language(&values);
        if let Err(error) = state.write_settings(values) {
            log::warn!("the language was not saved: {error:#}");
        }
    }
    // The sound opens after the language page: with the screen off on that page, Android would keep its stream playing.
    let mut audio = audio::Audio::open(&sdl);
    audio.set_settings(AudioSettings::from_values(
        &crate::options::read_settings().unwrap_or_default(),
    ));
    machine.set_audio_frequency(audio::Audio::frequency());
    audio.set_music(music::library());
    // Kept open although no device may answer: it says when one is plugged in.
    let _devices = sdl.audio().inspect_err(|e| log::warn!("no sound subsystem: {e}")).ok();
    let mut pacer = Pacer::new(Duration::from_secs_f64(1.0 / machine.target_fps()));
    let mut stats_start = pacer.next;
    let mut stats_frames = 0_u32;
    // The Performance Hint session of the window's frames (Android; elsewhere it only keeps its target).
    // (the thread that draws the pictures in the background is one of them: it starts now so the session names it)
    let draw_threads: Vec<i32> =
        state.hd.as_mut().and_then(Hd::start_draw_worker).into_iter().collect();
    let mut perf = crate::perf_hint::Session::new(pacer.frame_time, &draw_threads);
    // Android: keep processing events while the game and its audio are suspended.
    #[cfg(target_os = "android")]
    let mut backgrounded = false;
    #[cfg(target_os = "android")]
    let mut setup_hold: Option<Instant> = None;
    'main: loop {
        // The window frame's work for the Performance Hint session: from here to just before the present.
        let frame_started = Instant::now();
        for event in events.poll_iter() {
            // Wait for this pad's own button events. Its temporary Escape must not quit the game.
            #[cfg(target_os = "android")]
            if let Event::KeyDown { scancode: Some(sc), raw, .. }
            | Event::KeyUp { scancode: Some(sc), raw, .. } = event
                && crate::input::pad_escape(sc, raw)
            {
                continue;
            }
            video.handle_event(&mut ui_input, &event);
            match event {
                Event::Quit { .. } => break 'main,
                // Android: either focus loss (Home) or the activity pause (screen off) can come first.
                #[cfg(target_os = "android")]
                Event::Window { win_event: WindowEvent::FocusLost, .. }
                | Event::AppWillEnterBackground { .. }
                | Event::AppDidEnterBackground { .. }
                | Event::AppTerminating { .. } => {
                    input.clear();
                    state.touch.cancel_all();
                    if !backgrounded {
                        backgrounded = true;
                        video.suspend();
                        crate::logger::background(true);
                        // The battery save as on desktop, then the whole state for a kill in the background.
                        save_sram(machine);
                        state.saves.retry(state.hd.as_ref());
                        if !discard_on_play
                            && paths::persists()
                            && !session.is_active()
                            && env.verify.is_none()
                        {
                            match crate::android_lifecycle::save(machine, state.hd.as_ref()) {
                                Ok(()) => log::info!("in the background: SRAM and state saved"),
                                Err(e) => log::warn!("saving the background state failed: {e:#}"),
                            }
                        }
                        // Closing the device can take a moment. Get the state onto disk first.
                        audio.suspend();
                    }
                }
                #[cfg(target_os = "android")]
                Event::Window { win_event: WindowEvent::FocusGained, .. }
                | Event::AppWillEnterForeground { .. }
                | Event::AppDidEnterForeground { .. } => {
                    if backgrounded {
                        backgrounded = false;
                        crate::logger::background(false);
                        video.resume();
                        audio.reopen(&sdl);
                        discard_on_play = true;
                        // The clock starts over: the time spent away is not owed to the game.
                        pacer.next = Instant::now();
                        stats_start = pacer.next;
                        stats_frames = 0;
                        log::info!("in the foreground again");
                    }
                }
                #[cfg(target_os = "android")]
                Event::AppLowMemory { .. } => {
                    log::warn!("the system is low on memory: the HD art read so far is let go");
                    if let Some(hd) = state.hd.as_mut() {
                        hd.low_memory();
                    }
                }
                // The Android back key opens the touch MENU (and backs out of it).
                Event::KeyDown { scancode: Some(Scancode::AcBack), repeat: false, .. }
                    if state.touch.enabled =>
                {
                    state.touch.back_key();
                }
                Event::KeyDown { scancode: Some(sc), repeat: false, .. } => {
                    if let Some(device) = state.hd.as_ref().and_then(Hd::listening) {
                        // A key box of the Controls page waits: it gets the press, the game and the
                        // shortcuts do not.
                        if let (Some(capture), Some(hd)) =
                            (bindings::capture_key(device, sc), state.hd.as_mut())
                        {
                            hd.capture(capture);
                        }
                    } else {
                        let hotkey = state.bindings.key_hotkey(sc);
                        match route_key(hotkey, video.text_focus()) {
                            KeyRoute::Quit => break 'main,
                            KeyRoute::Action(action) => actions.push(action),
                            KeyRoute::Game => input.key(&state.bindings, sc, true),
                            KeyRoute::TextField => {}
                        }
                    }
                }
                Event::KeyUp { scancode: Some(sc), .. } => input.key(&state.bindings, sc, false),
                Event::FingerDown { finger_id, x, y, .. } if state.touch.enabled => {
                    state.touch.finger_down(finger_id as i64, touch_point(&video, x, y));
                }
                Event::FingerMotion { finger_id, x, y, .. } if state.touch.enabled => {
                    state.touch.finger_motion(finger_id as i64, touch_point(&video, x, y));
                }
                Event::FingerUp { finger_id, .. } if state.touch.enabled => {
                    state.touch.finger_up(finger_id as i64, false);
                }
                Event::FingerCanceled { finger_id, .. } if state.touch.enabled => {
                    state.touch.finger_up(finger_id as i64, true);
                }
                Event::GamepadButtonDown { which, button, .. } => {
                    state.touch.pad_used();
                    if let Some(device) = state.hd.as_ref().and_then(Hd::listening) {
                        if let (Some(capture), Some(hd)) =
                            (state.bindings.capture_button(device, button), state.hd.as_mut())
                        {
                            hd.capture(capture);
                        }
                    } else if let Some(hotkey) = state.bindings.pad_hotkey(button) {
                        actions.extend(PanelAction::from_hotkey(hotkey));
                    } else {
                        input.gamepad_button(which, &state.bindings, button, true);
                    }
                }
                Event::GamepadButtonUp { which, button, .. } => {
                    input.gamepad_button(which, &state.bindings, button, false);
                }
                Event::GamepadAxisMotion { which, axis, value, .. } => {
                    if input.gamepad_axis(which, axis, value) {
                        state.touch.pad_used();
                    }
                }
                Event::AudioDeviceAdded { iscapture: false, .. } => {
                    #[cfg(target_os = "android")]
                    if backgrounded {
                        continue;
                    }
                    audio.reopen(&sdl);
                }
                Event::GamepadAdded { which, .. } => {
                    if let Some(subsystem) = &gamepad_subsystem {
                        match subsystem.open(which) {
                            Ok(pad) => {
                                log::info!("gamepad connected: {}", pad.name().unwrap_or_default());
                                gamepads.push(pad);
                            }
                            Err(e) => log::warn!("opening gamepad failed: {e}"),
                        }
                    }
                }
                Event::GamepadRemoved { which, .. } => {
                    gamepads.retain(|pad| pad.id().ok() != Some(which));
                    input.remove_gamepad(which);
                }
                Event::Window { win_event, .. } => match win_event {
                    WindowEvent::Minimized => video.set_minimized(true),
                    WindowEvent::Restored | WindowEvent::Maximized => {
                        video.set_minimized(false);
                        video.handle_resize();
                    }
                    WindowEvent::Resized(..) | WindowEvent::PixelSizeChanged(..) => {
                        video.handle_resize();
                    }
                    WindowEvent::FocusLost => {
                        input.clear();
                        state.touch.cancel_all();
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        #[cfg(target_os = "android")]
        if backgrounded {
            // Focus can be lost without an activity pause, when SDL polls without waiting.
            std::thread::sleep(Duration::from_millis(20));
            continue 'main;
        } else if discard_on_play {
            // Home can arrive while the window opens. Keep the state through the first
            // event poll, then remove it before the game can make a newer battery save.
            crate::android_lifecycle::discard();
            discard_on_play = false;
        }
        if state.touch.enabled {
            let before = state.touch.orient();
            state.touch.set_screen(video.screen_points());
            state.orient_video(before);
            let label = match state.controls.speed.multiplier() {
                2 => "x2",
                4 => "x4",
                8 => "x8",
                _ => "x1",
            };
            let battle = ssd_game::gameplay::in_battle(machine.wram());
            // A real pad has a stick and face buttons: the keyboard-like devices some phones and emulators list do not.
            let pad_here = gamepads.iter().any(|pad| {
                pad.has_axis(sdl3::gamepad::Axis::LeftX)
                    && pad.has_button(sdl3::gamepad::Button::South)
            });
            state.touch.set_status(label, state.controls.slot, pad_here, battle);
            state.touch.packs =
                state.hd.as_ref().is_some_and(|hd| hd.can_open_packs(machine.wram()));
            for out in state.touch.take_out() {
                match out {
                    touch::Out::Speed => actions.push(PanelAction::CycleSpeed),
                    touch::Out::Save => actions.push(PanelAction::SaveState),
                    touch::Out::Load => actions.push(PanelAction::LoadState),
                    touch::Out::Slot(slot) => actions.push(PanelAction::SelectSlot(slot)),
                    touch::Out::Cheats => actions.push(PanelAction::BattleCheats),
                    touch::Out::Packs => {
                        if let Some(hd) = state.hd.as_mut() {
                            hd.open_packs(machine.wram());
                        }
                    }
                    touch::Out::Pause(true) => {
                        if !state.controls.paused && !touch_paused {
                            actions.push(PanelAction::TogglePause);
                            touch_paused = true;
                        }
                    }
                    touch::Out::Pause(false) => {
                        if touch_paused {
                            touch_paused = false;
                            if state.controls.paused {
                                actions.push(PanelAction::TogglePause);
                            }
                        }
                    }
                    touch::Out::Haptic => touch::haptic(),
                    touch::Out::Persist => persist_touch(&mut state),
                    touch::Out::Quit => break 'main,
                    touch::Out::Language | touch::Out::Restart => {
                        if out == touch::Out::Language {
                            forget_language(&mut state);
                        }
                        // The launch loop starts the game again (Android); a desktop run has none, and Restart
                        // and Change language there wait for the next start.
                        #[cfg(target_os = "android")]
                        {
                            keep_chapter();
                            crate::setup::request(crate::setup::Forced::Relaunch);
                            break 'main;
                        }
                    }
                }
            }
            input.set_touch(state.touch.pressed());
        }
        if std::mem::take(&mut state.release_input) {
            input.clear();
        }
        // The game does not see the keys a text field is typing.
        let mut pad = if video.text_focus() { Joypad::default() } else { input.joypad() };
        if state.touch.enabled && state.hd.is_some() {
            // Enhanced: Select + Start held for two seconds opens the touch MENU (the game sees neither while both are held).
            (pad.select, pad.start) = state.touch.chord(Instant::now(), pad.select, pad.start);
        }
        if state.touch.enabled && state.touch.mode != touch::Mode::Play {
            // A window of the touch MENU is up: the pad moves its cursor, and the game (paused) and the HD menus see nothing.
            for key in touch_keys(touch_previous, pad) {
                state.touch.pad_key(key);
            }
            touch_previous = pad;
            if state.touch.mode == touch::Mode::Play {
                // The press that closed it is let go, so the game does not get it.
                input.clear();
            }
            pad = Joypad::default();
        } else {
            touch_previous = pad;
        }
        // The keys of the host are the HD's navigation while the HD has the curtain; the game only
        // sees them when it has no curtain (the driver ignores them otherwise).
        if let Some(hd) = state.hd.as_mut() {
            // Y held moves the pack under the Data packs screen's cursor (see `Nav::key_mods`).
            hd.set_y_held(pad.y);
            for key in hd::keys_pressed(hd_previous, pad) {
                hd.key(key, machine.wram());
            }
            // Start closes the Cards screen (a key of its own: the other screens have none)
            if pad.start && !hd_previous.start {
                hd.close_menu();
            }
        }
        hd_previous = pad;
        // A request of the Data packs screen: the game restarts into the set or the chapter it asks for, and this run ends.
        // A refusal (a set the checks do not take) stays on the screen.
        // "Install a pack...": the picker's file is copied while the game goes on, and the screen lists it.
        if let Some(answer) = packs::poll_install()
            && let Some(hd) = state.hd.as_mut()
        {
            match answer {
                Ok(info) => {
                    hd.set_mods_alert(packs::installed_line(&info));
                    hd.add_pack(info);
                }
                Err(message) => hd.set_mods_alert(message),
            }
        }
        if let Some(answer) = packs::poll_uninstall()
            && let Some(hd) = state.hd.as_mut()
        {
            match answer {
                Ok(gone) => {
                    hd.remove_pack(&gone.id, &gone.name, &gone.off);
                    hd.set_mods_alert(gone.line());
                }
                Err(message) => hd.set_mods_alert(message),
            }
        }
        // While the host works on one request (a copy, a set being checked) the screen takes no other.
        if let Some(request) = state.hd.as_mut().and_then(hd::Hd::take_mods_request)
            && packs::busy().is_none()
        {
            match packs::take_up(request) {
                // Under way: a file is picked, or a set checked and written (the answer comes below).
                None => {}
                Some(Ok(())) => break 'main,
                Some(Err(message)) => {
                    if let Some(hd) = state.hd.as_mut() {
                        hd.set_mods_alert(message);
                    }
                }
            }
        }
        match packs::poll_apply() {
            Some(Ok(())) => break 'main,
            Some(Err(message)) => {
                if let Some(hd) = state.hd.as_mut() {
                    hd.set_mods_alert(message);
                }
            }
            None => {}
        }
        if let Some(hd) = state.hd.as_mut() {
            hd.set_mods_busy(packs::busy());
        }
        // What the Options ask of the program: the log (every platform) and, on Android, the setup of the Game page.
        let asked = state.hd.as_mut().and_then(Hd::take_setup_request);
        if asked == Some(ssd_menus::options::Opens::Log) && paths::persists() {
            crate::logger::show();
        }
        // "Restart game" of the Options: this run ends and writes its files, and `main` starts the same one again.
        #[cfg(not(target_os = "android"))]
        if asked == Some(ssd_menus::options::Opens::Restart) {
            packs::ask_same_run();
            break 'main;
        }
        load_game(&mut state, machine, session, &env);
        // Android: the Options' Game page asks for the setup (Enhanced); in Classic, Select + Start held for two seconds
        // does (Classic has no Options). The game ends and the launch loop shows the page.
        #[cfg(target_os = "android")]
        {
            use crate::setup::{Forced, request};
            let asked = match asked {
                Some(ssd_menus::options::Opens::Mode) => Some(Forced::Mode),
                Some(ssd_menus::options::Opens::Pack) => Some(Forced::Pack),
                _ => None,
            };
            let held = state.hd.is_none() && pad.select && pad.start;
            let long_hold = if held {
                setup_hold.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(2)
            } else {
                setup_hold = None;
                false
            };
            if let Some(forced) = asked.or(long_hold.then_some(Forced::Mode)) {
                keep_chapter();
                request(forced);
                break 'main;
            }
        }
        for action in std::mem::take(&mut actions) {
            apply_action(action, &mut state, machine, session, &mut env, pad, &mut audio);
        }
        refresh_controls(&mut state, session, machine, &env);
        let speed = state.controls.speed;
        if shown != (speed, state.controls.slot) {
            shown = (speed, state.controls.slot);
            video.set_title(&window_title(shown.0, shown.1));
        }

        // The Gameplay page's battle animation speed: the attack animation runs that many machine frames to one frame
        // of the screen (every frame whole, so the outcome is the original's), on top of the speed of the hotkey.
        let boost = state.hd.as_ref().map_or(1, |hd| hd.driver().animation_factor(machine.wram()));
        let multiplier = speed.multiplier() * boost;
        let scene;
        let mut frames_run = 0_u32;
        let mut requested = 0_u32;
        if std::mem::take(&mut state.sound_stale) {
            audio.silence_queued();
        }
        let running = env.verify.is_none() && (!state.controls.paused || state.step_once);
        if running {
            requested = if state.step_once { 1 } else { pacer.frames(multiplier, Instant::now()) };
            state.stages = Stages::default();
            state.real_time = multiplier <= 1;
            (frames_run, scene) =
                window_frames(&mut state, machine, session, &env, pad, &mut audio, requested)?;
            audio.set_paused(false);
            pacer.note_cost(frames_run, state.stages.frames());
            stats_frames += frames_run;
        } else {
            audio.set_paused(true);
            // Nothing ran: the picture on show is the last frame's, which Latency Smooth may still be drawing
            settle_draw(&mut state, machine);
            scene = state.hd.as_ref().and_then(|hd| hd.scene(machine.wram()));
        }
        let real_time = multiplier <= 1 && !state.controls.paused;
        let shown = state.video.scale;
        let frame = WindowFrame {
            real_time,
            frames: frames_run,
            cost: state.stages.frames(),
            picture: state.stages.hd,
            frame_time: pacer.frame_time,
        };
        if let Some(scale) = state.auto_scale.as_mut().and_then(|watch| watch.note(shown, frame)) {
            log::info!(
                "Remastered: the {shown}x picture kept making frames late; the scale is now {scale}x \
                 (Options > Video changes it)"
            );
            state.scale_stepped_down(scale, video.now());
            persist_scale(&mut state, scale);
        }
        if std::mem::take(&mut state.video_apply) {
            video.set_fullscreen(state.video.fullscreen);
            video.set_vsync(state.video.vsync);
            if let Some(enhanced) = enhanced.as_mut() {
                enhanced.options = state.video.hd();
            }
        }
        if verify_tick(&mut state, &mut env) {
            refresh_replays(&mut state, &env);
        }
        let now = video.now();
        if let Some(text) = state.saves.tick(state.hd.as_ref(), now) {
            state.panel.push_long_notice(text, now);
        }
        let rate = fps.add(now, frames_run);
        if state.touch.enabled && state.touch.settings.show_fps {
            let (queued_ms, gaps) = audio.health();
            state.touch.stats =
                Some(format!("{rate:.1} fps · sound {queued_ms:.0} ms · {gaps} gaps"));
        }
        note_wram(&mut state, machine);
        if any_verify(machine)
            && let Some(routine) = state.watch.update(&machine.hook_stats())
        {
            state.panel.push_toast(
                format!("Divergence in {routine} \u{2014} saved for repro"),
                Tab::Replays,
                now,
            );
        }

        // While paused this re-presents the last frame (a state load shows up here too). Skipped
        // while minimised, but the loop keeps pacing below so it does not spin the CPU.
        let status = header_status(machine, &state.history, rate);
        let registers = machine.cpu_registers();
        let controls = state.controls;
        let verify_labels = env.verify.as_ref().map(|run| {
            let routines = run.report().hook_stats.len();
            [
                "machine A \u{b7} pure original".to_owned(),
                format!("machine B \u{b7} {routines} routines in Rust"),
            ]
        });
        let picture = fallback_picture(&state, machine, enhanced.as_mut(), env.verify.is_some());
        let (views, aspect) = game_views(
            state.hd_view.as_ref(),
            state.view.as_ref(),
            machine,
            picture.as_ref(),
            env.verify.as_ref(),
            state.video,
        );
        let views = shape_views(views, state.video.shape(), &mut shape_buffer);
        // The HD menu on screen is `scene`, from this frame's state: nothing on the field, nothing in Classic.
        let touch_view = (state.touch.enabled && !state.panel.open).then_some(&state.touch);
        let overlay = state.hd.as_ref().and_then(|hd| {
            hd.overlay(machine.wram(), machine.vram(), machine.sram(), aspect, touch_view)
        });
        let history = &state.history;
        let panel = &mut state.panel;
        let mut hd_art = shaped_art(state.hd.as_mut(), state.video);
        let symbols = env.symbols();
        let shown: &Machine = machine;
        perf.report_frame(frame_started.elapsed(), pacer.frame_time);
        video.present(&views, &mut ui_input, |ui, games| {
            let view = View {
                status,
                controls: &controls,
                registers: &registers,
                recording: panel.replays.recording.is_some(),
                verify_labels: verify_labels.clone(),
                machine: shown,
                symbols,
                history,
                touch: touch_view,
            };
            let art = hd_art.as_deref_mut();
            let layer = frame_layer(scene.as_ref(), overlay.as_ref(), art);
            ui::draw(ui, &view, games, panel, &mut actions, layer);
        })?;
        if video.take_rebuilt()
            && let Some(art) = hd_art.as_deref_mut()
        {
            art.forget_textures();
        }

        if let Some(kind) = state.shot.take() {
            let result = take_screenshot(
                kind,
                &mut video,
                &views,
                (scene.as_ref(), overlay.as_ref()),
                hd_art,
                machine,
                state.ppu_stale,
            );
            match &result {
                Ok((png, state)) => log::info!(
                    "screenshot saved to {} (state beside it at {})",
                    png.display(),
                    state.display()
                ),
                Err(e) => log::warn!("screenshot failed: {e}"),
            }
            let now = video.now();
            state.panel.push_notice(screenshot::notice(&result), now);
        }

        let elapsed = stats_start.elapsed();
        if elapsed >= Duration::from_secs(5) {
            log::debug!("{:.2} frames/s", f64::from(stats_frames) / elapsed.as_secs_f64());
            stats_start = Instant::now();
            stats_frames = 0;
        }

        pacer.wait(multiplier, requested, env.verify.is_some());
    }
    // The last try for what could not be written (the battery save has its own, see `flush_after`).
    state.saves.retry(state.hd.as_ref());
    Ok(())
}

/// Takes a screenshot into the screenshots folder: the picture of the window without the debug panel (`Window`:
/// the game views and the HD layer, drawn as the window draws them, at the window's size in pixels), or the PPU's own
/// frame (`Frame`). Writes the machine's state beside it, named the same, so the picture can be played back with
/// `xtask shots --state-in`. Returns the two paths.
fn take_screenshot(
    kind: screenshot::Kind,
    video: &mut video::Video,
    views: &[GameView<'_>],
    (scene, overlay): (Option<&ssd_menus::DrawList>, Option<&ssd_menus::DrawList>),
    mut art: Option<&mut hd::Art>,
    machine: &Machine,
    ppu_stale: bool,
) -> std::io::Result<(PathBuf, PathBuf)> {
    let redrawn = skipped_frame(machine, ppu_stale);
    let (width, height, rgba) = match kind {
        screenshot::Kind::Window => video
            .capture(views, |ui, games| {
                ui::draw_game(
                    ui,
                    games,
                    frame_layer(scene, overlay, art.as_deref_mut()),
                    hd::on_title(machine.wram()),
                );
            })
            .map_err(std::io::Error::other)?,
        screenshot::Kind::Frame => original_frame(machine, redrawn.as_ref()),
    };
    let png =
        screenshot::save(&screenshot::folder(), screenshot::Stamp::now(), width, height, &rgba)?;
    let state = screenshot::save_state(&png, &state_bytes(machine, redrawn))?;
    Ok((png, state))
}

/// The plain renderer reproduces the PPU's pixels when the window drew its picture from the log.
fn skipped_frame(machine: &Machine, stale: bool) -> Option<ssd_hd::Frame> {
    if !stale {
        return None;
    }
    ssd_hd::Renderer::new().render(machine.frame_log()?).ok()
}

/// A state stores the PPU buffer, but not the render log. A paused load shows that buffer.
fn state_bytes(machine: &Machine, redrawn: Option<ssd_hd::Frame>) -> Vec<u8> {
    match redrawn {
        Some(frame) => machine.save_state_with_pixels(&frame.pixels),
        None => machine.save_state(),
    }
}

/// The PPU's own frame as RGBA, with its size.
fn original_frame(machine: &Machine, redrawn: Option<&ssd_hd::Frame>) -> (u32, u32, Vec<u8>) {
    if let Some(frame) = redrawn {
        let rgba = frame.pixels.iter().flat_map(|c| [c.r, c.g, c.b, 255]).collect();
        return (frame.width as u32, frame.height as u32, rgba);
    }
    let frame = machine.frame();
    (frame.size.width, frame.size.height, screenshot::frame_rgba(&frame))
}

/// Windowed run: clock-paced at the core's target rate, audio queued to SDL, video via wgpu.
/// `mode` is the hook mode the machine starts in; `switch` lets the panel change it and run
/// the replays' checks.
#[allow(clippy::too_many_arguments)]
pub fn run_windowed(
    rom: Vec<u8>,
    hooks: Option<&HookSetup>,
    mode: HooksArg,
    switch: Option<&HookSwitch>,
    ruleset: Ruleset,
    mut session: Session,
    enhanced: Option<HdOptions>,
    start: Start,
) -> anyhow::Result<RunStats> {
    enhanced_session(&mut session, ruleset)?;
    let mut layer = hd_layer(&rom, ruleset)?;
    if let Some(hd) = layer.as_mut().filter(|_| session.is_playing()) {
        hd.set_replaying();
    }
    let mut machine = new_machine(rom.clone(), hooks, &mut session)?;
    let result =
        windowed_loop(&mut machine, &rom, &mut session, mode, switch, layer, enhanced, start);
    let result = flush_after(&mut machine, result);
    session.finish(result)?;
    Ok(machine.hook_stats())
}

// --- UI snapshots ----------------------------------------------------------------------------

/// Runs the frames of `request` headless, applies its script, and writes the debug panel, drawn
/// offscreen by the window's own code, to its PNG. No window is opened and no input is read. The
/// result is that of [`run_headless`], so a verify run still reports its divergences.
pub fn run_ui_snapshot(
    rom: Vec<u8>,
    request: &snapshot::Request<'_>,
    hooks: Option<&HookSetup>,
    switch: Option<&HookSwitch>,
    mode: HooksArg,
    ruleset: Ruleset,
    mut session: Session,
) -> anyhow::Result<RunStats> {
    enhanced_session(&mut session, ruleset)?;
    let mut machine = new_machine(rom.clone(), hooks, &mut session)?;
    let result = draw_snapshot(&mut machine, &rom, request, switch, mode, ruleset, &mut session);
    let result = flush_after(&mut machine, result);
    session.finish(result)?;
    Ok(machine.hook_stats())
}

/// The body of [`run_ui_snapshot`]: the frames, the script, then one frame of the panel.
fn draw_snapshot(
    machine: &mut Machine,
    rom: &[u8],
    request: &snapshot::Request<'_>,
    switch: Option<&HookSwitch>,
    mode: HooksArg,
    ruleset: Ruleset,
    session: &mut Session,
) -> anyhow::Result<()> {
    // The GPU comes first: without an adapter the run fails before it plays a frame.
    let (width, height) = request.size;
    let mut offscreen = snapshot::Offscreen::new(width, height)?;
    let mut state = WindowState::new(Controls::new(
        mode,
        HooksSwitch::Allowed,
        !session.is_active(),
        !session.is_active(),
    ));
    state.hd = hd_layer(rom, ruleset)?;
    state.touch = Touch::new(
        request.touch,
        touch::settings::Settings::default(),
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, height as f32)),
    );
    if let Some(hd) = state.hd.as_mut().filter(|_| session.is_playing()) {
        hd.set_replaying();
    }
    let mut env = Env { rom, switch, verify: None };
    state.scaled = request.enhanced;
    if let Some(options) = request.enhanced {
        (state.video.scale, state.video.look) = (options.scale, options.look);
    }
    if request.enhanced.is_some() {
        machine.set_line_log(true);
    }
    refresh_controls(&mut state, session, machine, &env);
    refresh_replays(&mut state, &env);
    for _ in 0..request.frames {
        if session.playback_over(machine) {
            log::info!("the replay ends at frame {}", machine.frame_count());
            break;
        }
        // The HD menu runs on every frame, and a replay's host events are made with the frame.
        let (pad, events) = hd_frame(&mut state, machine, session, Joypad::default());
        let stops = Stops { frame_end: true, ..Stops::default() };
        state.frame_start = Some(FrameStart::before(machine.frame_count(), machine.wram()));
        session.run(machine, pad, &events, &mut NullAudio, &stops)?;
        observe(&mut state, machine);
    }
    // The menu lines press live: a replay that has ended hands the buttons to the script.
    if session.playback_over(machine) {
        session.stop_playback();
    }
    for line in request.script {
        let done = match &line.command {
            Command::Shot(path) => {
                let out = Path::new(path);
                write_picture(out, request, &mut offscreen, machine, &mut state, &env)
            }
            _ => run_script_line(line, &mut state, machine, session, &mut env),
        };
        done.with_context(|| format!("UI script, line {}", line.number))?;
        load_game(&mut state, machine, session, &env);
        refresh_controls(&mut state, session, machine, &env);
    }
    write_picture(request.out, request, &mut offscreen, machine, &mut state, &env)
}

/// Writes the window's picture of the frame the machine is at, drawn offscreen, to the PNG `out`.
fn write_picture(
    out: &Path,
    request: &snapshot::Request<'_>,
    offscreen: &mut snapshot::Offscreen,
    machine: &mut Machine,
    state: &mut WindowState,
    env: &Env<'_>,
) -> anyhow::Result<()> {
    let (width, height) = request.size;
    let rom = env.rom;
    let hd_view = current_hd_view(state.hd_view.as_ref(), machine);
    let picture = match request.enhanced {
        Some(options) if hd_view.is_none() => {
            Enhanced::new(options, rom).picture(machine, state.frame_start.as_ref())
        }
        _ => None,
    };
    let registers = machine.cpu_registers();
    // Nothing is paced here, so the header shows the rate the window runs at.
    let status = header_status(machine, &state.history, machine.target_fps() as f32);
    let controls = state.controls;
    let mut shape_buffer = filter::Buffer::default();
    let (views, aspect) = game_views(
        state.hd_view.as_ref(),
        state.view.as_ref(),
        machine,
        picture.as_ref(),
        None,
        state.video,
    );
    let views = shape_views(views, state.video.shape(), &mut shape_buffer);
    let mut actions = Vec::new();
    state.touch.packs = state.hd.as_ref().is_some_and(|hd| hd.can_open_packs(machine.wram()));
    let scene = state.hd.as_ref().and_then(|hd| hd.scene(machine.wram()));
    let touch_view = (state.touch.enabled && !state.panel.open).then_some(&state.touch);
    let overlay = state.hd.as_ref().and_then(|hd| {
        hd.overlay(machine.wram(), machine.vram(), machine.sram(), aspect, touch_view)
    });
    let mut hd_art = shaped_art(state.hd.as_mut(), state.video);
    let view = View {
        status,
        controls: &controls,
        registers: &registers,
        recording: state.panel.replays.recording.is_some(),
        verify_labels: None,
        machine,
        symbols: env.symbols(),
        history: &state.history,
        touch: touch_view,
    };
    let pixels = offscreen.draw(&views, |ui, games| {
        let art = hd_art.as_deref_mut();
        let layer = frame_layer(scene.as_ref(), overlay.as_ref(), art);
        ui::draw(ui, &view, games, &mut state.panel, &mut actions, layer);
    })?;
    // Without input the panel asks for nothing: an action here would be a bug in the drawing.
    debug_assert!(actions.is_empty(), "drawing asks for nothing without input");
    png::write_rgba(out, width, height, &pixels)
        .with_context(|| format!("writing {}", out.display()))?;
    log::info!("UI snapshot written to {}", out.display());
    Ok(())
}

/// Carries out one line of a UI script, with the actions the window's controls and panel make.
fn run_script_line(
    line: &Line,
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    env: &mut Env<'_>,
) -> anyhow::Result<()> {
    match &line.command {
        Command::Panel { open } => {
            if state.panel.open != *open {
                act(PanelAction::TogglePanel, state, machine, session, env);
            }
        }
        Command::Tab(tab) => act(PanelAction::OpenTab(*tab), state, machine, session, env),
        Command::Pause => {
            if !state.controls.paused {
                act(PanelAction::TogglePause, state, machine, session, env);
            }
        }
        Command::Step(kind) => {
            // The step buttons are disabled while the game runs: the script says so too.
            if state.controls.paused {
                act(PanelAction::Debug(DebugAction::Step(*kind)), state, machine, session, env);
            } else {
                log::warn!("UI script, line {}: a step needs the game paused", line.number);
            }
        }
        Command::Frames(count) => {
            snapshot_frames(*count, Joypad::default(), state, machine, session, env)?;
        }
        Command::Hold(pad, count) => {
            // The buttons are live: a replay still playing stops here.
            if session.is_playing() {
                session.stop_playback();
            }
            snapshot_frames(*count, *pad, state, machine, session, env)?;
            snapshot_frames(1, Joypad::default(), state, machine, session, env)?;
        }
        Command::Write { address, bytes } => machine.write_wram(*address, bytes)?,
        Command::Window(pad, count) => {
            session.stop_playback();
            let mut audio = audio::Audio::muted();
            for _ in 0..*count {
                window_frames(state, machine, session, env, *pad, &mut audio, 1)?;
            }
        }
        Command::WindowKey(key) => {
            session.stop_playback();
            let hd = state.hd.as_mut().context("window keys need --mode enhanced")?;
            hd.key(*key, machine.wram());
        }
        Command::Load(path) => {
            let bytes = std::fs::read(path).with_context(|| format!("reading {path}"))?;
            session.stop_playback();
            machine.load_state(&bytes).with_context(|| format!("loading {path}"))?;
            if let Some(hd) = state.hd.as_mut() {
                let path = Path::new(path);
                restore_menu(
                    hd,
                    machine,
                    read_session(path).as_deref(),
                    saves::read_field(path).as_deref(),
                );
            }
            rebase_picture(state, machine);
        }
        Command::View(aspect) => {
            state.video.aspect = *aspect;
            // The battle's windows read the row itself.
            if let Some(hd) = state.hd.as_mut() {
                hd.pc_options_mut().set("video.aspect", *aspect as i64);
                hd.set_aspect(*aspect);
            }
        }
        Command::Dump(path) => {
            std::fs::write(path, machine.wram()).with_context(|| format!("writing {path}"))?;
        }
        // Drawn by the caller, which has the offscreen renderer.
        Command::Shot(_) => {}
        Command::Select(target) => {
            let address =
                tab_memory::parse_target(target, env.symbols()).map_err(anyhow::Error::msg)?;
            state.panel.memory.select(address, target.as_str());
        }
        Command::Breakpoint(target) => {
            // The field's own check first: a name that is nothing is an error, not a notice.
            let empty = Symbols::default();
            let symbols = env.symbols().unwrap_or(&empty);
            debugger::parse_target(target, symbols).map_err(anyhow::Error::msg)?;
            state.panel.debug.target.clone_from(target);
            act(PanelAction::Debug(DebugAction::AddBreakpoint), state, machine, session, env);
        }
        Command::Mode { routine, mode } => {
            let key = routine_key(routine, env.symbols())?;
            act(PanelAction::SetRoutineMode { key, mode: *mode }, state, machine, session, env);
        }
        Command::Install(path) => {
            let answer = packs::install_picked(path);
            let hd = state.hd.as_mut().context("install needs --mode enhanced")?;
            match answer {
                Ok(info) => {
                    hd.set_mods_alert(packs::installed_line(&info));
                    hd.add_pack(info);
                }
                Err(message) => hd.set_mods_alert(message),
            }
        }
        Command::Touch(text) => {
            anyhow::ensure!(state.touch.enabled, "touch lines need --touch-ui");
            state.touch.script(text).map_err(anyhow::Error::msg)?;
        }
        Command::Menu(menu) => {
            anyhow::ensure!(state.hd.is_some(), "menu lines need --mode enhanced");
            // A menu line presses live: a replay still playing stops here, and the script goes on
            // with the buttons of the menu.
            if session.is_playing() {
                log::info!(
                    "UI script, line {}: the replay stops; the menu presses live",
                    line.number
                );
                session.stop_playback();
            }
            match *menu {
                MenuCommand::Open => {
                    if let Some(hd) = state.hd.as_mut() {
                        hd.open();
                    }
                    run_hd_choice(state, machine, session)?;
                }
                MenuCommand::Key(key) => {
                    if let Some(hd) = state.hd.as_mut() {
                        hd.key(key, machine.wram());
                    }
                    run_hd_choice(state, machine, session)?;
                }
                MenuCommand::Close => {
                    if let Some(hd) = state.hd.as_mut() {
                        hd.close_menu();
                    }
                    run_hd_choice(state, machine, session)?;
                }
                MenuCommand::Tab(tab) => {
                    if let Some(hd) = state.hd.as_mut() {
                        hd.set_tab(tab);
                    }
                    run_hd_choice(state, machine, session)?;
                }
                MenuCommand::Press(capture) => {
                    let hd = state.hd.as_mut().context("menu lines need --mode enhanced")?;
                    anyhow::ensure!(
                        hd.listening().is_some(),
                        "line {}: no key box waits for a key",
                        line.number
                    );
                    hd.capture(capture);
                }
                MenuCommand::BattleCheats => {
                    let battle = ssd_game::gameplay::in_battle(machine.wram());
                    let hd = state.hd.as_mut().context("menu lines need --mode enhanced")?;
                    anyhow::ensure!(
                        battle && hd.open_battle_cheats(),
                        "line {}: the Cheats open over a battle only (in a battle: {battle})",
                        line.number
                    );
                }
                MenuCommand::Show(show) => {
                    let wanted = match show {
                        MenuShow::Field => Screen::Command,
                        MenuShow::Menu => Screen::Menu,
                        MenuShow::Items => Screen::Items,
                        MenuShow::Cheats => Screen::Cheats,
                        MenuShow::Options => Screen::Options,
                        MenuShow::Mods => Screen::Mods,
                        MenuShow::Status => Screen::Status,
                        MenuShow::Cards => Screen::Cards,
                        MenuShow::Text => Screen::Text,
                        MenuShow::Save => Screen::Save,
                        MenuShow::Order => Screen::Order,
                    };
                    let hd = state.hd.as_ref().context("menu lines need --mode enhanced")?;
                    let curtain = hd.driver().curtain();
                    let on_screen = curtain == Curtain::Up && hd.driver().nav().screen() == wanted;
                    anyhow::ensure!(
                        on_screen,
                        "the HD shows {curtain:?} on {:?}, not {wanted:?} (the last choice: {:?})",
                        hd.driver().nav().screen(),
                        hd.driver().last_outcome()
                    );
                }
            }
        }
    }
    Ok(())
}

/// Frames a menu line's choice may run before it counts as stuck.
const HD_SNAPSHOT_LIMIT: u32 = 20_000;

/// Runs the presses of the HD choice that a menu line started, to their end, with the picture not
/// drawn (the curtain hides the game meanwhile). Nothing runs when no choice is under way.
fn run_hd_choice(
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
) -> anyhow::Result<()> {
    for _ in 0..HD_SNAPSHOT_LIMIT {
        if !state.hd.as_ref().is_some_and(hd::Hd::busy) {
            return Ok(());
        }
        let (pad, events) = hd_frame(state, machine, session, Joypad::default());
        let stops = Stops { frame_end: true, ..Stops::default() };
        state.frame_start = Some(FrameStart::before(machine.frame_count(), machine.wram()));
        session.run(machine, pad, &events, &mut NullAudio, &stops)?;
        observe(state, machine);
    }
    anyhow::bail!("the HD menu's choice did not end in {HD_SNAPSHOT_LIMIT} frames")
}

/// What the window does for `action`, for a snapshot: no live input and no sound.
fn act(
    action: PanelAction,
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    env: &mut Env<'_>,
) {
    apply_action(action, state, machine, session, env, Joypad::default(), &mut NullAudio);
}

/// Runs up to `count` frames as the window does while it runs: a breakpoint ends the run early
/// and pauses the machine. A script runs its frames even while the machine is paused, since it
/// asks for them. `live` is the joypad held.
fn snapshot_frames(
    count: u64,
    live: Joypad,
    state: &mut WindowState,
    machine: &mut Machine,
    session: &mut Session,
    env: &Env<'_>,
) -> anyhow::Result<()> {
    let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
    for _ in 0..count {
        // The HD menu, when it has the curtain, presses for the frame; otherwise `live` is what is pressed.
        let (pad, events) = hd_frame(state, machine, session, live);
        state.frame_start = Some(FrameStart::before(machine.frame_count(), machine.wram()));
        let stopped = session.run(machine, pad, &events, &mut NullAudio, &stops)?;
        if let Stopped::Breakpoint { key } = stopped {
            breakpoint_stop(state, machine, env.symbols(), key);
            break;
        }
        observe(state, machine);
    }
    Ok(())
}

/// The key of a routine of the symbols file in the Routines tab: its address.
fn routine_key(name: &str, symbols: Option<&Symbols>) -> anyhow::Result<u32> {
    let symbols =
        symbols.context("the symbols file could not be read: there is no routine to set")?;
    symbols
        .routines()
        .iter()
        .find(|routine| routine.name == name)
        .map(|routine| routine.address)
        .with_context(|| format!("no routine named `{name}` in the symbols file"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        SharedStore, sram_counter_machine, sram_counter_rom, updated_pack_rom,
    };
    use crate::ui_script;
    use ssd_oracle::{FrameStats, FsSaveStore, MemorySaveStore};

    #[test]
    fn fill_removes_only_the_borders_at_any_picture_scale() {
        let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        assert_eq!(fill_uv(744, None), whole, "wide map");
        assert_eq!(fill_uv(256, None), whole, "original frame");
        let battle =
            egui::Rect::from_min_max(egui::pos2(58.0 / 372.0, 0.0), egui::pos2(314.0 / 372.0, 1.0));
        assert_eq!(fill_uv(744, Some((116, 512))), battle);
    }

    #[test]
    fn the_fallback_pictures_conditions_are_those_of_the_work_ram_before_its_frame() {
        let action = |unit: u8| {
            let mut wram = vec![0_u8; 0x20000];
            wram[0x24] = 0x04;
            wram[0x1401] = unit;
            wram
        };
        let of = ssd_hd::Conditions::of_work_ram;
        // Noted before frame 8 ran, on the work RAM frame 7 ended with
        let started = Some(FrameStart::before(7, &action(107)));
        assert_eq!(FrameStart::conditions(started.as_ref(), 8, &action(80)), of(&action(107)));
        // Another frame than the one noted (a state was loaded), or none noted: the work RAM as it is
        assert_eq!(FrameStart::conditions(started.as_ref(), 20, &action(80)), of(&action(80)));
        assert_eq!(FrameStart::conditions(None, 8, &action(80)), of(&action(80)));
    }

    #[test]
    fn the_watchs_step_down_is_the_pages_choice_and_the_player_is_told() {
        let controls = Controls::new(HooksArg::Original, HooksSwitch::Allowed, true, true);
        let mut state = WindowState::new(controls);
        let start = crate::options::video::start(&Values::new(), None, None);
        (state.video, state.video_saved) = (start.shown, start.saved);
        state.scaled = Some(state.video.hd());
        state.auto_scale = Some(AutoScale::default());
        state.scale_stepped_down(2, 100.0);
        assert_eq!((state.video.scale, state.video_saved.scale), (2, 2));
        assert_eq!(state.scaled.map(|hd| hd.scale), Some(2));
        assert!(
            state.video_apply && state.auto_scale.is_none(),
            "applied, and nothing more is watched"
        );
        let notice = "Picture scale lowered to 2x for smoother play. Change it in Options > Video.";
        assert_eq!(state.panel.notice(109.0), Some(notice));
        assert_eq!(state.panel.notice(110.0), None);
        // The player takes 4x back on the page: it is a change like any other, and it stays.
        let mut values = Values::new();
        crate::options::video::store_scale(&mut values, 4);
        state.video_apply = false;
        state.video_changed(&values);
        assert_eq!((state.video.scale, state.video_saved.scale), (4, 4));
        assert!(state.video_apply && state.auto_scale.is_none());
    }

    #[test]
    fn a_change_of_the_page_reaches_the_picture_and_the_window_but_a_flag_keeps_its_choice() {
        let controls = Controls::new(HooksArg::Original, HooksSwitch::Allowed, true, true);
        let mut state = WindowState::new(controls);
        let start = crate::options::video::start(&Values::new(), Some(3), None);
        (state.video, state.video_saved) = (start.shown, start.saved);
        state.scaled = Some(state.video.hd());
        let mut values = Values::new();
        values.set("video.scanlines", 2);
        state.video_changed(&values);
        assert!(std::mem::take(&mut state.video_apply), "the window is told");
        assert_eq!(state.video.filters.scanlines, 2);
        assert_eq!(state.scaled.map(|o| o.scale), Some(3), "the flag's scale stays");
        values.set("video.scale", 4);
        state.video_changed(&values);
        assert_eq!(
            state.scaled.map(|o| o.scale),
            Some(6),
            "the page's scale shows once it is changed"
        );
        values.remove("video.scale");
        state.video_changed(&values);
        assert_eq!(state.scaled.map(|o| o.scale), Some(4), "a revert goes back to the default");
    }

    #[test]
    fn a_replay_that_plays_writes_no_sidecar_file() {
        use ssd_game::menu::driver::Frame;
        use ssd_menus::cheats::{Cheats, SavedCheats};
        let saved = SavedCheats { slot: 0, checksum: 1, marked: false, cheats: Cheats::neutral() };
        let frame = Frame {
            pad: Joypad::default(),
            events: Vec::new(),
            saved: None,
            saved_cheats: Some(saved),
            saved_mods: Some((0, 1)),
            saved_options: true,
            settings: None,
            video: None,
        };
        assert_eq!(
            sidecar_writes(&frame, false),
            saves::Beside { bags: false, cheats: true, mods: true },
            "a live run saves its cheats and mods"
        );
        assert_eq!(
            sidecar_writes(&frame, true),
            saves::Beside::default(),
            "a replay keeps the sidecars"
        );
    }

    /// A machine that has run long enough for its SRAM to change, with that change not yet in
    /// its store (the core only persists every 30 frames).
    fn machine_with_unsaved_sram() -> (Machine, SharedStore) {
        let (mut machine, store) = sram_counter_machine();
        for _ in 0..10 {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        assert_ne!(store.get("sav").map(|sav| sav[0]), Some(machine.sram().unwrap()[0]));
        (machine, store)
    }

    fn assert_saved(machine: &Machine, store: &SharedStore) {
        let sav = store.get("sav").expect("SRAM persisted");
        assert_eq!(sav[0], machine.sram().unwrap()[0]);
    }

    #[test]
    fn a_failed_run_still_flushes_sram_and_its_own_error_wins() {
        let (mut machine, store) = machine_with_unsaved_sram();
        let error =
            flush_after(&mut machine, Err::<(), _>(anyhow::anyhow!("window lost"))).unwrap_err();
        assert_eq!(error.to_string(), "window lost");
        assert_saved(&machine, &store);
    }

    #[test]
    fn a_good_run_flushes_sram_and_returns_its_value() {
        let (mut machine, store) = machine_with_unsaved_sram();
        assert_eq!(flush_after(&mut machine, Ok(7)).unwrap(), 7);
        assert_saved(&machine, &store);
    }

    #[test]
    fn a_failing_flush_is_an_error_after_a_good_run_and_not_after_a_failed_one() {
        let (mut machine, store) = machine_with_unsaved_sram();
        store.refuse_writes(true);
        let error = flush_after(&mut machine, Ok(())).unwrap_err();
        assert!(format!("{error:#}").contains("saving SRAM"), "{error:#}");
        assert!(format!("{error:#}").contains("disk full"), "{error:#}");
        let error = flush_after(&mut machine, Err::<(), _>(anyhow::anyhow!("boom"))).unwrap_err();
        assert_eq!(error.to_string(), "boom");
    }

    fn window_state(hooks_switch: HooksSwitch) -> WindowState {
        WindowState::new(Controls::new(HooksArg::Original, hooks_switch, true, true))
    }

    #[test]
    fn loading_a_state_outside_battle_restores_the_full_controls_on_the_first_picture() {
        let (machine, _store) = sram_counter_machine();
        let mut state = window_state(HooksSwitch::Allowed);
        state.touch.enabled = true;
        state.touch.settings.auto_battle = true;
        state.touch.set_status("x1", 1, false, true);
        assert!(state.touch.minimal);

        rebase_picture(&mut state, &machine);
        assert!(!state.touch.minimal);
    }

    #[test]
    fn turning_the_phone_restores_the_aspect_chosen_for_that_orientation() {
        use touch::settings::Orient;

        let mut state = window_state(HooksSwitch::Allowed);
        let mut hd = Hd::for_test();
        // One choice in an older file, then the player widens only landscape.
        let pc = hd.pc_options_mut();
        pc.set("video.aspect", 1);
        crate::options::video::remember_portrait(pc);
        pc.set("video.aspect", 0);
        state.hd = Some(hd);
        let portrait = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(412.0, 914.0));
        state.touch = Touch::new(true, touch::settings::Settings::default(), portrait);
        state.orient_video(Orient::Landscape);
        assert!(state.video.shape().crop, "the taller picture above the buttons");
        let mut values = state.hd.as_ref().unwrap().driver().options().pc.clone();
        state.touch.settings.store(&mut values);
        let saved = state.settings_for_file(values);
        assert_eq!(saved.get("video.aspect"), Some(0));
        assert_eq!(saved.get("video.portrait_aspect"), Some(1));
        state
            .touch
            .set_screen(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(914.0, 412.0)));
        state.orient_video(Orient::Portrait);
        assert!(!state.video.shape().crop, "the wider map");
    }

    /// A complete log of 224 lines with `lines` set to `regs` and nothing else.
    fn log_of(regs: ssd_oracle::LineRegs, lines: u16) -> ssd_oracle::FrameLog {
        ssd_oracle::FrameLog {
            complete: true,
            height: 224,
            h_hi_res: false,
            v_hi_res: false,
            entries: (1..=lines)
                .map(|scanline| ssd_oracle::LineEntry { scanline, regs, ..Default::default() })
                .collect(),
            cgram_start: vec![0; 256],
            cgram_writes: Vec::new(),
            vram: vec![0; 32768],
            vram_writes: Vec::new(),
            oam_low: vec![0; 512],
            oam_high: vec![0; 32],
            oam_writes: Vec::new(),
        }
    }

    #[test]
    fn a_frame_is_drawable_when_the_enhanced_renderer_does_not_refuse_it() {
        use ssd_oracle::LineRegs;
        let drawn = |log: &ssd_oracle::FrameLog| ssd_hd::Renderer::new().render(log).is_ok();
        let mut cases = Vec::new();
        for bg_mode in 0..=7 {
            cases.push(log_of(LineRegs { bg_mode, ..LineRegs::default() }, 224));
        }
        for tweak in [
            |regs: &mut LineRegs| regs.interlaced = true,
            |regs: &mut LineRegs| regs.pseudo_h_hi_res = true,
            |regs: &mut LineRegs| regs.pseudo_obj_hi_res = true,
        ] {
            let mut regs = LineRegs::default();
            tweak(&mut regs);
            // (from the middle of the frame on: the lines before are plain)
            let mut log = log_of(LineRegs::default(), 100);
            log.entries.extend(log_of(regs, 224).entries.split_off(100));
            cases.push(log);
        }
        let mut incomplete = log_of(LineRegs::default(), 224);
        incomplete.complete = false;
        let mut h_hi_res = log_of(LineRegs::default(), 224);
        h_hi_res.h_hi_res = true;
        let mut v_hi_res = log_of(LineRegs::default(), 224);
        v_hi_res.v_hi_res = true;
        cases.extend([incomplete, h_hi_res, v_hi_res, log_of(LineRegs::default(), 0)]);
        for (at, log) in cases.iter().enumerate() {
            assert_eq!(drawable(Some(log)), drawn(log), "case {at}");
        }
        assert!(!drawable(None), "no log, no picture");
    }

    fn symbols_switch() -> HookSwitch {
        let symbols = concat!(env!("CARGO_MANIFEST_DIR"), "/../../re/symbols.toml");
        HookSwitch::load(Some(Path::new(symbols)), None).unwrap()
    }

    /// A machine that has played a frame in Rust for `rng_next_a`'s share (with a measured mean of
    /// 11, if `mean` is some), and a window with one frame of 90 original and 10 Rust instructions.
    fn header_fixture(mean: Option<f64>) -> (Machine, FrameHistory) {
        let (mut machine, _store) = sram_counter_machine();
        symbols_switch().apply(&mut machine, HooksArg::Rust).unwrap();
        if let Some(mean) = mean {
            machine.set_mean_instructions(&[("rng_next_a".to_owned(), mean)]);
        }
        let mut history = FrameHistory::default();
        let stats = FrameStats {
            frame: 1,
            original_instructions: 90,
            rust_instructions_estimated: 10,
            ..FrameStats::default()
        };
        history.record(Some(stats), 0);
        (machine, history)
    }

    #[test]
    fn the_header_shows_a_dash_while_the_means_of_the_routines_in_rust_are_missing() {
        let (machine, history) = header_fixture(None);
        let status = header_status(&machine, &history, 60.0);
        assert!(status.means_missing);
        assert_eq!(status.rust_percent, None, "no figure without the means");
        let (machine, history) = header_fixture(Some(11.0));
        let status = header_status(&machine, &history, 60.0);
        assert!(!status.means_missing);
        assert_eq!(status.rust_percent, Some(10.0), "10 Rust of 100 instructions of the window");
    }

    #[test]
    fn the_means_survive_a_table_that_is_dropped_and_installed_again() {
        let switch = symbols_switch();
        let (mut machine, _store) = sram_counter_machine();
        switch.apply(&mut machine, HooksArg::Rust).unwrap();
        machine.set_mean_instructions(&[("rng_next_a".to_owned(), 11.0)]);
        let mut state = window_state(HooksSwitch::Allowed);
        keep_means(&mut state, &machine);
        // Original code has no table, and a table without counters starts again at zero.
        switch.apply(&mut machine, HooksArg::Original).unwrap();
        switch.apply(&mut machine, HooksArg::Rust).unwrap();
        let mean = |machine: &Machine| {
            machine
                .hook_stats()
                .iter()
                .find(|(name, _)| name == "rng_next_a")
                .unwrap()
                .1
                .mean_instructions
        };
        assert_eq!(mean(&machine), 0.0, "the counters of the dropped table are gone");
        after_table_change(&mut state, &mut machine);
        assert_eq!(mean(&machine), 11.0, "the kept mean is back");
    }

    /// A replay of three frames on [`sram_counter_rom`], written to `path`.
    fn record_three_frames(path: &Path, rom: &[u8]) {
        let mut recording = Session::new(None, Some(path), rom).unwrap();
        let mut machine =
            recording.power_on(rom.to_vec(), || Ok(Box::new(MemorySaveStore::default()))).unwrap();
        for _ in 0..3 {
            recording.run_frame(&mut machine, Joypad::default(), &mut NullAudio).unwrap();
        }
        recording.finish(Ok(())).unwrap();
    }

    #[test]
    fn loading_waits_for_a_replay_to_end_and_the_freezes_for_it_to_stop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run.ssdreplay");
        let rom = sram_counter_rom();
        record_three_frames(&path, &rom);
        let mut session = Session::new(Some(&path), None, &rom).unwrap();
        let mut machine =
            session.power_on(rom.clone(), || Ok(Box::new(MemorySaveStore::default()))).unwrap();
        let env = Env { rom: &rom, switch: None, verify: None };
        let mut state = window_state(HooksSwitch::Allowed);
        state.panel.replays.playing = Some("run".to_owned());
        state.replay_over_logged = true;

        refresh_controls(&mut state, &session, &machine, &env);
        assert!(!state.controls.load_allowed && !state.controls.freezes_allowed, "playing");
        for _ in 0..3 {
            session.run_frame(&mut machine, Joypad::default(), &mut NullAudio).unwrap();
        }
        refresh_controls(&mut state, &session, &machine, &env);
        assert!(state.controls.load_allowed, "the replay has ended: loading is back");
        assert!(!state.controls.freezes_allowed, "freezes wait for Stop replay");

        stop_playback(&mut state, &mut session);
        refresh_controls(&mut state, &session, &machine, &env);
        assert!(state.controls.freezes_allowed, "stopped: freezes are back");
        assert_eq!(state.panel.replays.playing, None);
        assert!(!state.replay_over_logged, "the next end is logged again");
        stop_playback(&mut state, &mut session);
    }

    #[test]
    fn a_recording_starts_from_the_sram_the_machine_it_replaces_has() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let rom = sram_counter_rom();
        // The old machine saves to the file the recording's machine loads its SRAM from.
        let store = FsSaveStore::new(paths::saves_dir(), "ssd").unwrap();
        let mut machine = Machine::new(rom.clone(), Box::new(store)).unwrap();
        for _ in 0..10 {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        let sram = machine.sram().unwrap().to_vec();
        let mut state = window_state(HooksSwitch::Allowed);
        let mut session = Session::default();
        begin_recording(
            &mut state,
            &mut machine,
            &mut session,
            &rom,
            &dir.path().join("run.ssdreplay"),
        );
        assert!(session.is_recording());
        assert_eq!(machine.sram().unwrap(), &sram[..], "the SRAM the old machine had, saved");
        session.finish(Ok(())).unwrap();
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn actions_change_the_loop_state_and_reach_the_machine() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        paths::set_persistent(true);
        let switch = HookSwitch::load(
            Some(std::path::Path::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../re/symbols.toml"
            ))),
            None,
        )
        .unwrap();
        let rom = sram_counter_rom();
        let (mut machine, _store) = sram_counter_machine();
        let mut session = Session::default();
        let mut env = Env { rom: &rom, switch: Some(&switch), verify: None };
        let mut state = window_state(HooksSwitch::Allowed);
        let mut audio = NullAudio;
        let mut act = |state: &mut WindowState, machine: &mut Machine, action| {
            apply_action(
                action,
                state,
                machine,
                &mut session,
                &mut env,
                Joypad::default(),
                &mut audio,
            );
        };

        act(&mut state, &mut machine, PanelAction::NextFrame);
        assert!(!state.step_once, "nothing to step while running");
        act(&mut state, &mut machine, PanelAction::TogglePause);
        act(&mut state, &mut machine, PanelAction::NextFrame);
        assert!(state.controls.paused && state.step_once);

        act(&mut state, &mut machine, PanelAction::TogglePanel);
        assert!(state.panel.open);

        act(&mut state, &mut machine, PanelAction::SetHooks(HooksArg::Rust));
        assert_eq!(state.controls.hooks, HooksArg::Rust);
        assert!(machine.hook_table().is_some());
        act(&mut state, &mut machine, PanelAction::SetHooks(HooksArg::Original));
        assert!(machine.hook_table().is_none());

        // Slot 2: a saved state loads again.
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        act(&mut state, &mut machine, PanelAction::SelectSlot(2));
        act(&mut state, &mut machine, PanelAction::SaveState);
        assert!(hotkeys::state_path(2).exists());
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        assert_eq!(machine.frame_count(), 2);
        assert!(!state.sound_stale);
        act(&mut state, &mut machine, PanelAction::LoadState);
        assert_eq!(machine.frame_count(), 1, "the state of slot 2 is back");
        assert!(state.sound_stale, "the queued sound is from before the state");
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_run_that_does_not_persist_keeps_its_states_in_memory() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        paths::set_persistent(false);
        let (mut machine, _store) = sram_counter_machine();
        let mut state = window_state(HooksSwitch::Allowed);
        let mut session = Session::default();
        let mut env = Env { rom: &[], switch: None, verify: None };
        let mut audio = NullAudio;
        machine.run_frame(Joypad::default(), &mut audio).unwrap();
        apply_action(
            PanelAction::SaveState,
            &mut state,
            &mut machine,
            &mut session,
            &mut env,
            Joypad::default(),
            &mut audio,
        );
        assert!(!paths::states_dir().exists(), "no state file, and no states folder");
        machine.run_frame(Joypad::default(), &mut audio).unwrap();
        assert_eq!(machine.frame_count(), 2);
        apply_action(
            PanelAction::LoadState,
            &mut state,
            &mut machine,
            &mut session,
            &mut env,
            Joypad::default(),
            &mut audio,
        );
        assert_eq!(machine.frame_count(), 1, "the state saved in this run is back");
        assert!(!paths::states_dir().exists());
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_screenshot_is_asked_for_by_a_window_and_ignored_by_a_run_that_does_not_persist() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let shots = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var(screenshot::DIR_ENV, shots.path().join("pictures")) };
        let (mut machine, _store) = sram_counter_machine();
        let mut state = window_state(HooksSwitch::Allowed);
        let mut session = Session::default();
        let mut env = Env { rom: &[], switch: None, verify: None };
        let mut audio = NullAudio;
        let mut press = |state: &mut WindowState, action| {
            apply_action(
                action,
                state,
                &mut machine,
                &mut session,
                &mut env,
                Joypad::default(),
                &mut audio,
            );
        };
        paths::set_persistent(false);
        press(&mut state, PanelAction::Screenshot);
        press(&mut state, PanelAction::ScreenshotFrame);
        assert_eq!(state.shot, None, "a headless, snapshot or replay run takes no screenshot");
        assert!(!shots.path().join("pictures").exists());
        paths::set_persistent(true);
        press(&mut state, PanelAction::Screenshot);
        assert_eq!(state.shot, Some(screenshot::Kind::Window));
        press(&mut state, PanelAction::ScreenshotFrame);
        assert_eq!(state.shot, Some(screenshot::Kind::Frame));
        paths::set_persistent(false);
        assert!(!shots.path().join("pictures").exists(), "asking writes nothing: the loop does");
        unsafe { std::env::remove_var(screenshot::DIR_ENV) };
    }

    #[test]
    fn a_locked_hook_mode_stays_as_it_is() {
        let (mut machine, _store) = sram_counter_machine();
        let mut state = window_state(HooksSwitch::Locked("recording"));
        let mut session = Session::default();
        let mut env = Env { rom: &[], switch: None, verify: None };
        let mut audio = NullAudio;
        apply_action(
            PanelAction::SetHooks(HooksArg::Rust),
            &mut state,
            &mut machine,
            &mut session,
            &mut env,
            Joypad::default(),
            &mut audio,
        );
        assert_eq!(state.controls.hooks, HooksArg::Original);
        assert!(machine.hook_table().is_none());
    }

    #[test]
    fn the_pacer_runs_the_speed_on_time_and_what_it_owes_when_behind_up_to_what_a_batch_holds() {
        let frame = Duration::from_millis(16);
        let mut pacer = Pacer::new(frame);
        let start = pacer.next;
        assert_eq!(pacer.frames(1, start), 1, "speed 1 on time is a frame");
        // a screen at 24 Hz: 42 ms a window frame, two frames owed on top of this one
        assert_eq!(pacer.frames(1, start + Duration::from_millis(42)), 3);
        assert_eq!(
            pacer.frames(1, start + Duration::from_secs(1)),
            CATCH_UP,
            "never more than that"
        );
        assert_eq!(pacer.frames(4, start), 4, "on time: the speed's frames");
        // 48 ms behind at speed 4 (4 ms a frame): 12 more frames are owed; 2 ms a frame lets 25 in
        // a batch
        assert_eq!(pacer.frames(4, start + Duration::from_millis(48)), 16);
        assert_eq!(pacer.frames(8, start + Duration::from_secs(10)), 25, "never more than fit");
        // A frame that costs 20 ms still gets the speed's frames: the speed is not the batch's to cut
        pacer.cost = Duration::from_millis(20);
        assert_eq!(pacer.frames(4, start + Duration::from_secs(1)), 4);
        // Frames that cost 0.1 ms: the batch stops at the cap
        pacer.cost = Duration::from_micros(100);
        assert_eq!(pacer.frames(8, start + Duration::from_secs(10)), MAX_BATCH);
    }

    #[test]
    fn the_pacer_smooths_what_a_frame_costs_and_starts_over_when_far_behind() {
        let mut pacer = Pacer::new(Duration::from_millis(16));
        pacer.cost = Duration::from_millis(4);
        pacer.note_cost(0, Duration::from_secs(9));
        assert_eq!(pacer.cost, Duration::from_millis(4), "no frame, no news");
        pacer.note_cost(4, Duration::from_millis(32));
        assert_eq!(pacer.cost, Duration::from_millis(5), "(3 x 4 + 8) / 4 ms");
        // A second behind: no wait, and the clock starts over from now
        pacer.next = Instant::now() - Duration::from_secs(1);
        let before = Instant::now();
        pacer.wait(4, 4, false);
        assert!(before.elapsed() < Duration::from_millis(100), "no sleep when behind");
        assert!(pacer.next + Duration::from_millis(100) > before, "the clock was reset");
    }

    #[test]
    fn window_title_shows_speed_and_slot() {
        let title = window_title(Speed::default().next(), 3);
        assert_eq!(title, format!("{} — ×2 — slot 3", crate::TITLE));
    }

    #[test]
    fn a_breakpoint_pauses_the_run_and_the_banner_names_it() {
        let (mut machine, _store) = sram_counter_machine();
        let mut state = window_state(HooksSwitch::Allowed);
        // The wait loop of the test ROM (`LDA $4210` at $800A).
        machine.set_breakpoint(0x00_800A);
        let mut session = Session::default();
        let mut audio = NullAudio;
        let ran = run_frames(
            &mut state,
            &mut machine,
            &mut session,
            None,
            Joypad::default(),
            &mut audio,
            1,
        )
        .unwrap();
        assert_eq!(ran, 0, "a frame the breakpoint stopped is not counted");
        assert!(state.history.is_empty(), "nor noted for the figures");
        assert!(state.controls.paused, "the breakpoint pauses the machine");
        let banner = state.panel.debug.banner.clone().expect("a stop banner");
        assert_eq!(banner.title, "$00800A");
        assert_eq!(state.panel.debug.breakpoints.len(), 0, "set on the machine, not in the list");
    }

    #[test]
    fn a_script_frames_line_stops_at_a_breakpoint_and_pauses() {
        let (mut machine, _store) = sram_counter_machine();
        let mut state = window_state(HooksSwitch::Allowed);
        machine.set_breakpoint(0x00_800A);
        let mut session = Session::default();
        let env = Env { rom: &[], switch: None, verify: None };
        snapshot_frames(5, Joypad::default(), &mut state, &mut machine, &mut session, &env)
            .unwrap();
        assert!(machine.frame_count() < 5, "the breakpoint ends the run early");
        assert!(state.controls.paused);
        let banner = state.panel.debug.banner.clone().expect("a stop banner");
        assert_eq!(banner.title, "$00800A");
    }

    #[test]
    fn a_routine_key_is_the_address_the_routines_tab_uses() {
        let symbols =
            Symbols::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../../re/symbols.toml")).unwrap();
        let rng = symbols.routines().iter().find(|r| r.name == "rng_next_a").unwrap();
        assert_eq!(routine_key("rng_next_a", Some(&symbols)).unwrap(), rng.address);
        assert!(routine_key("no_such_routine", Some(&symbols)).is_err());
        assert!(routine_key("rng_next_a", None).is_err(), "no symbols, no routine");
    }

    /// The panel drawn offscreen over the synthetic ROM: a PNG of the requested size, and four
    /// places of it in the colours the panel draws them (its ground, the game area, the header,
    /// the selected tab's underline). Probes, not an exact picture: the layout may move, the
    /// colours may not.
    #[test]
    fn a_ui_snapshot_writes_the_open_panel_at_the_requested_size() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let switch = HookSwitch::load(
            Some(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../re/symbols.toml"))),
            None,
        )
        .unwrap();
        let script = ui_script::parse("panel open\ntab routines\n").unwrap();
        let out = dir.path().join("panel.png");
        let request = snapshot::Request {
            frames: 2,
            out: &out,
            size: (1440, 900),
            script: &script,
            enhanced: None,
            touch: false,
        };
        run_ui_snapshot(
            sram_counter_rom(),
            &request,
            None,
            Some(&switch),
            HooksArg::Original,
            Ruleset::classic(),
            Session::default(),
        )
        .unwrap();

        let (width, height, pixels) = png::decode_rgba(&std::fs::read(&out).unwrap());
        assert_eq!((width, height), (1440, 900));
        let at = |x: u32, y: u32| {
            let i = ((y * width + x) * 4) as usize;
            [pixels[i], pixels[i + 1], pixels[i + 2]]
        };
        let rgb = |colour: egui::Color32| {
            let [r, g, b, _] = colour.to_array();
            [r, g, b]
        };
        assert_eq!(at(1200, 600), rgb(crate::theme::PANEL), "the panel, below its rows");
        assert_eq!(at(500, 450), [0, 0, 0], "the game frame, centred (forced blank: black)");
        assert_eq!(at(700, 20), rgb(crate::theme::PANEL), "the header bar");
        assert_eq!(at(1045, 79), rgb(crate::theme::ACCENT), "the underline of the Routines tab");
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_script_line_that_cannot_run_fails_the_snapshot_and_writes_nothing() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let switch = HookSwitch::load(
            Some(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../re/symbols.toml"))),
            None,
        )
        .unwrap();
        let script = ui_script::parse("panel open\nselect no_such_symbol\n").unwrap();
        let out = dir.path().join("never.png");
        let request = snapshot::Request {
            frames: 1,
            out: &out,
            size: (320, 200),
            script: &script,
            enhanced: None,
            touch: false,
        };
        let error = run_ui_snapshot(
            sram_counter_rom(),
            &request,
            None,
            Some(&switch),
            HooksArg::Original,
            Ruleset::classic(),
            Session::default(),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("UI script, line 2"), "{error:#}");
        assert!(!out.exists(), "no picture for a script that failed");
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_state_loaded_in_remastered_keeps_the_saves_and_in_classic_brings_its_own() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        paths::set_persistent(false);
        let env = Env { rom: &[], switch: None, verify: None };
        for remastered in [true, false] {
            let (mut machine, store) = sram_counter_machine();
            let mut state = window_state(HooksSwitch::Allowed);
            state.hd = remastered.then(Hd::for_test);
            let run = |machine: &mut Machine| {
                for _ in 0..40 {
                    machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
                }
            };
            run(&mut machine);
            let old = machine.sram().unwrap().to_vec();
            apply_controls(PanelAction::SaveState, &mut state, &mut machine, &env);
            run(&mut machine);
            let new = machine.sram().unwrap().to_vec();
            assert_ne!(old[0], new[0], "the game saved again since the state");
            apply_controls(PanelAction::LoadState, &mut state, &mut machine, &env);
            assert_eq!(machine.frame_count(), 40, "the game is back at the state");
            let kept = machine.sram().unwrap().to_vec();
            assert_eq!(kept == new, remastered, "the newer save is still there in Remastered");
            assert_eq!(kept == old, !remastered, "a Classic state is the whole console");
            machine.flush_saves().unwrap();
            assert_eq!(store.get("sav"), Some(kept), "and the save file has the same");
        }
    }

    /// A windowed run with its files in a folder of their own, for a test that holds [`paths::ENV_LOCK`].
    fn persisting_in(data: &Path) {
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data) };
        crate::chapter::configure(None);
        paths::set_persistent(true);
    }

    fn no_more_persisting() {
        paths::set_persistent(false);
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_save_file_that_cannot_be_written_does_not_end_the_game() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        persisting_in(data.path());
        // A folder in the place of the temporary file: every write of `ssd.sav` fails, as on a full disk.
        let blocked = paths::saves_dir().join("ssd.sav.tmp");
        std::fs::create_dir_all(&blocked).unwrap();
        let mut machine =
            Machine::new(sram_counter_rom(), saves::battery_saves().unwrap()).unwrap();
        let mut state = window_state(HooksSwitch::Allowed);
        let mut session = Session::default();
        let none = Joypad::default();
        let mut run = |state: &mut WindowState, machine: &mut Machine| {
            run_frames(state, machine, &mut session, None, none, &mut NullAudio, 40)
                .expect("the game goes on")
        };
        assert_eq!(run(&mut state, &mut machine), 40);
        let told = state.saves.tick(None, 100.0).expect("the player is told");
        assert!(told.contains("could not be written"), "{told}");
        assert_eq!(state.saves.tick(None, 101.0), None, "the notice is up");
        // The game goes on saving; what waits is the last save, and a machine that starts now has it.
        run(&mut state, &mut machine);
        assert!(state.saves.tick(None, 110.0).is_some(), "tried again, and told again");
        let sram = machine.sram().unwrap().to_vec();
        assert!(flush_after(&mut machine, Ok(())).is_err(), "the end of the game says it too");
        assert_eq!(saves::battery_saves().unwrap().load("sav").unwrap(), Some(sram.clone()));
        // The disk takes it again.
        std::fs::remove_dir(&blocked).unwrap();
        assert_eq!(state.saves.tick(None, 111.0), None, "not yet time");
        assert!(state.saves.tick(None, 120.0).is_some_and(|told| told.contains("written now")));
        assert_eq!(std::fs::read(paths::saves_dir().join("ssd.sav")).unwrap(), sram);
        assert_eq!(state.saves.tick(None, 130.0), None);
        no_more_persisting();
    }

    #[test]
    fn a_state_loaded_while_paused_in_remastered_runs_one_frame_for_its_picture() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        persisting_in(data.path());
        let env = Env { rom: &[], switch: None, verify: None };
        let (mut machine, _) = sram_counter_machine();
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        let mut state = window_state(HooksSwitch::Allowed);
        apply_controls(PanelAction::SaveState, &mut state, &mut machine, &env);
        let steps = |state: &mut WindowState, machine: &mut Machine| {
            apply_controls(PanelAction::LoadState, state, machine, &env);
            std::mem::take(&mut state.step_once)
        };

        state.controls.paused = true;
        assert!(!steps(&mut state, &mut machine), "Classic: the PPU draws every frame");
        state.hd = Some(Hd::for_test());
        assert!(steps(&mut state, &mut machine), "no other frame would draw the loaded state");
        state.panel.open = true;
        assert!(!steps(&mut state, &mut machine), "the debug panel gets the state as saved");
        state.panel.open = false;
        state.controls.paused = false;
        assert!(!steps(&mut state, &mut machine), "the next frame draws it");
        no_more_persisting();
    }

    #[test]
    fn a_state_saved_in_the_menu_keeps_its_own_backdrop() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        persisting_in(data.path());
        let mut env = Env { rom: &[], switch: None, verify: None };
        let (mut machine, _) = sram_counter_machine();
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        let mut state = window_state(HooksSwitch::Allowed);
        let mut hd = Hd::for_test();
        hd.note_field(&machine.frame());
        let picture = hd.field_bytes().unwrap();
        machine.write_wram(ssd_game::data::FIELD_STATE, &[1]).unwrap();
        machine.write_wram(ssd_game::data::MENU_DRAW_DONE, &[0x80]).unwrap();
        hd.frame(machine.wram(), machine.sram(), Joypad::default());
        assert!(hd.covers(machine.wram()));
        state.hd = Some(hd);
        apply_controls(PanelAction::SaveState, &mut state, &mut machine, &env);

        // A UI script that reproduces this slot sees the same field as Load state.
        let command = Command::Load(hotkeys::state_path(1).display().to_string());
        let line = Line { number: 1, command };
        state.hd = Some(Hd::for_test());
        run_script_line(&line, &mut state, &mut machine, &mut Session::default(), &mut env)
            .unwrap();
        assert_eq!(state.hd.as_ref().unwrap().field_bytes().as_ref(), Some(&picture));

        state.hd = Some(Hd::for_test());
        apply_controls(PanelAction::LoadState, &mut state, &mut machine, &env);
        assert_eq!(state.hd.as_ref().unwrap().field_bytes(), Some(picture));

        // A broken picture cannot prevent the load or leave the previous scene on screen.
        let field = hotkeys::state_path(1).with_extension("field");
        std::fs::write(&field, b"broken").unwrap();
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        apply_controls(PanelAction::LoadState, &mut state, &mut machine, &env);
        assert_eq!(machine.frame_count(), 1);
        assert!(state.hd.as_ref().unwrap().field_bytes().is_none());

        // Reusing the slot outside a menu drops its old picture.
        machine.write_wram(ssd_game::data::FIELD_STATE, &[0]).unwrap();
        state.hd.as_mut().unwrap().reset();
        apply_controls(PanelAction::SaveState, &mut state, &mut machine, &env);
        assert!(!field.exists());
        no_more_persisting();
    }

    #[test]
    fn a_state_whose_bag_cannot_be_written_leaves_the_older_state_whole() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        persisting_in(data.path());
        let (mut machine, _store) = sram_counter_machine();
        let file = write_slot(1, &machine.save_state(), Some(b"bag")).unwrap();
        let old = std::fs::read(&file).unwrap();
        assert_eq!(read_session(&file).as_deref(), Some(&b"bag"[..]));
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        // Either file cannot be written, as on a full disk: a folder is in the place of its temporary file.
        for blocked in ["slot1.hd.tmp", "slot1.ssdstate.tmp"] {
            let blocked = file.with_file_name(blocked);
            std::fs::create_dir(&blocked).unwrap();
            assert!(write_slot(1, &machine.save_state(), Some(b"new")).is_err());
            assert!(std::fs::read(&file).unwrap() == old, "{}", blocked.display());
            assert_eq!(read_session(&file).as_deref(), Some(&b"bag"[..]));
            std::fs::remove_dir(&blocked).unwrap();
        }
        // The player reads it on the screen.
        let env = Env { rom: &[], switch: None, verify: None };
        let mut state = window_state(HooksSwitch::Allowed);
        std::fs::create_dir(file.with_file_name("slot1.ssdstate.tmp")).unwrap();
        apply_controls(PanelAction::SaveState, &mut state, &mut machine, &env);
        let told = state.saves.tick(None, 1.0).expect("the player is told");
        assert!(told.starts_with("State 1 was not saved"), "{told}");
        // A state of Classic takes the place of both.
        std::fs::remove_dir(file.with_file_name("slot1.ssdstate.tmp")).unwrap();
        write_slot(1, &machine.save_state(), None).unwrap();
        assert_ne!(std::fs::read(&file).unwrap(), old);
        assert_eq!(read_session(&file), None);
        no_more_persisting();
    }

    #[test]
    fn a_slot_state_loads_on_its_own_data_and_is_refused_after_the_packs_are_updated() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        crate::chapter::configure(None);
        let machine = |rom| Machine::new(rom, Box::new(SharedStore::default())).unwrap();
        let mut old = machine(sram_counter_rom());
        for _ in 0..30 {
            old.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        write_slot(1, &old.save_state(), None).unwrap();

        let mut same = machine(sram_counter_rom());
        load_state(&mut same, 1).unwrap();
        assert_eq!(same.frame_count(), 30);
        let mut updated = machine(updated_pack_rom());
        let error = format!("{:#}", load_state(&mut updated, 1).unwrap_err());
        assert!(crate::chapter::made_with_other_data(&error), "{error}");
        assert_eq!(updated.frame_count(), 0, "the game is left as it was");
        // A damaged file is not an older pack's state.
        std::fs::write(hotkeys::state_path(2), [0xA5_u8; 64]).unwrap();
        let error = format!("{:#}", load_state(&mut updated, 2).unwrap_err());
        assert!(!crate::chapter::made_with_other_data(&error), "{error}");
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    /// A chapter as the Android Data packs screen starts it, through the launch loop's functions and the window's frames
    /// (the HD menus' driver), with no input: "Start again" over a folder whose save holds another game in two slots goes
    /// straight into the chapter's start and its first scene, and a Continue goes to the saved spot.
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-app -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn a_chapter_started_from_the_android_screen_plays_with_no_input() {
        const SCENE_FLAG: u8 = 40;
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let pack = packs::mods_dir().join("start");
        std::fs::create_dir_all(&pack).unwrap();
        let manifest = format!(
            "[pack]\nid = \"test.start\"\nname = \"Start\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\
             [[chapters]]\nfile = \"chapters.toml\"\n[[triggers]]\nfile = \"triggers.toml\"\n\
             [[scene]]\nid = 82\nfile = \"first.scene\"\n",
            ssd_rom::crc32(&rom)
        );
        let files = [
            ("pack.toml", manifest),
            (
                "chapters.toml",
                "[[chapter]]\nid = \"start\"\nname = \"Start\"\nmap = 5\nleader = [1024, 768]\n\
                 follower = [896, 648]\nparty = [{ character = 1 }, { character = 2 }]\n"
                    .to_owned(),
            ),
            (
                "triggers.toml",
                format!(
                    "[[trigger]]\nmap = 5\nrect = [992, 736, 64, 64]\nwhen = [\"not flag {SCENE_FLAG}\"]\n\
                     scene = 82\n"
                ),
            ),
            ("first.scene", format!("scene first:\n    setflag {SCENE_FLAG}\n    end\n")),
        ];
        for (name, text) in files {
            std::fs::write(pack.join(name), text).unwrap();
        }
        packs::write_set(&[]).unwrap();
        std::fs::write(
            packs::mods_dir().join(ssd_mod::set::FILE),
            ssd_mod::set::text(&["test.start".to_owned()]),
        )
        .unwrap();
        // What a New Game saved in a chapter session leaves: another game in slots 1 and 2, and the files beside it.
        let mut other = ssd_save::Slot::empty();
        other.set_position(
            ssd_save::Position { x: 2151, y: 2700 },
            ssd_save::Position { x: 2023, y: 2560 },
        );
        let mut save = ssd_save::SaveFile::blank();
        save.set_slot(0, &other).unwrap();
        save.set_slot(1, &other).unwrap();
        let dir = crate::chapter::folder("start");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ssd.sav"), save.as_bytes()).unwrap();
        for name in ["ssd.mods", "ssd.bag", "background.ssdstate", "background.hd"] {
            std::fs::write(dir.join(name), b"old").unwrap();
        }

        // The screen's "Start again", then the app again later: Continue.
        for (again, spot) in [(true, (1024, 768)), (false, (1040, 784))] {
            packs::ask_android_run(Some("start"), None, again);
            let mut args = packs::android_run_args(&["ssd-recompiled".into()]);
            // The setup adds the mode that was chosen (`setup::finish`).
            args.extend(["--mode".into(), "enhanced".into()]);
            let cli = <crate::Cli as clap::Parser>::parse_from(args);
            crate::chapter::configure(None);
            let loaded = crate::load_packs(&cli, &rom).expect("the set loads");
            let mut session = Session::default();
            session.set_packs(loaded.image);
            paths::set_persistent(true);
            crate::chapter::write_fresh().unwrap();
            if again {
                for name in ["ssd.bag", "background.ssdstate", "background.hd"] {
                    assert!(!dir.join(name).exists(), "{name} goes with the old save");
                }
            }
            enhanced_session(&mut session, Ruleset::enhanced()).unwrap();
            let mut machine = new_machine(rom.clone(), None, &mut session).unwrap();
            let mut state = WindowState::new(Controls::new(
                HooksArg::Original,
                HooksSwitch::Allowed,
                true,
                true,
            ));
            state.hd = hd_layer(&rom, Ruleset::enhanced()).unwrap();
            for _ in 0..900 {
                let (pad, events) = hd_frame(&mut state, &mut machine, &session, Joypad::default());
                let stops = Stops { frame_end: true, ..Stops::default() };
                session.run(&mut machine, pad, &events, &mut NullAudio, &stops).unwrap();
            }
            let wram = machine.wram();
            let word = |at: usize| u16::from_le_bytes([wram[at], wram[at + 1]]);
            assert_eq!((wram[0x24], wram[0x01A0]), (0, 5), "on the chapter's map, again {again}");
            assert_eq!((word(0x01A2), word(0x01A4)), spot, "again {again}");
            assert_eq!(wram[0x0190..0x0193], [1, 2, 0xFF], "the chapter's party");
            let flag = wram[0x0170 + usize::from(SCENE_FLAG / 8)] & (1 << (SCENE_FLAG % 8));
            assert_ne!(flag, 0, "the first scene ran (a Continue keeps its flag)");
            machine.flush_saves().unwrap();
            let kept = std::fs::read(dir.join("ssd.sav")).unwrap();
            let mut kept = ssd_save::SaveFile::from_bytes(&kept).unwrap();
            assert_eq!(
                kept.status(1).unwrap(),
                ssd_save::SlotStatus::Empty,
                "the other game is gone"
            );
            if again {
                // A later save of the chapter, at another spot.
                let mut slot = kept.slot(0).unwrap();
                slot.set_position(
                    ssd_save::Position { x: 1040, y: 784 },
                    ssd_save::Position { x: 912, y: 664 },
                );
                slot.set_flag(usize::from(SCENE_FLAG), true).unwrap();
                kept.set_slot(0, &slot).unwrap();
                std::fs::write(dir.join("ssd.sav"), kept.as_bytes()).unwrap();
            }
        }
        crate::chapter::configure(None);
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    /// The window's frames with the real game and its files in a folder of their own: a Continue and a Save of
    /// Remastered, then another save in Classic. After every frame, as after a power cut there, the save on the disk has its
    /// bag beside it; the save that was there before is in a copy, with its own files.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn a_save_goes_to_the_disk_whole_after_a_copy_of_the_one_before_it() {
        use ssd_menus::bag::{Bag, Class, Rules, Sidecar};
        const SLOT: usize = 1;
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let checksum = |sram: &[u8]| {
            let at = ssd_save::SLOT_BASES[SLOT] + ssd_save::CHECKSUM_OFFSET;
            u16::from_le_bytes([sram[at], sram[at + 1]])
        };
        // A save of the reference script, in the slot the run continues.
        let mut machine =
            Machine::new(rom.clone(), Box::new(ssd_oracle::MemorySaveStore::default())).unwrap();
        while machine.frame_count() < ssd_game::scripts::MENUS_FRAMES {
            let pad = ssd_game::scripts::menus_input(machine.frame_count());
            machine.run_frame(pad, &mut NullAudio).unwrap();
        }
        let mut file = ssd_save::SaveFile::from_bytes(machine.sram().unwrap()).unwrap();
        let mut slot = file.slot(0).unwrap();
        slot.set_items(&[ssd_save::Item { id: 3, attr: 0xC0 }]).unwrap();
        file.set_slot(SLOT, &slot).unwrap();
        let first = file.as_bytes().to_vec();
        let mut bag = Bag::new(Rules::default());
        for _ in 0..5 {
            bag.add(3, 0, Class::of(3, false)).unwrap();
        }
        let mut bags = Sidecar::empty();
        bags.store(SLOT as u8, checksum(&first), &bag);

        persisting_in(data.path());
        let dir = paths::saves_dir();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ssd.sav"), &first).unwrap();
        std::fs::write(dir.join("ssd.bag"), bags.to_bytes()).unwrap();
        let on_disk = |name: &str| std::fs::read(dir.join(name)).unwrap();
        let copies = || {
            let mut copies: Vec<_> = std::fs::read_dir(dir.join("backups"))
                .into_iter()
                .flatten()
                .map(|entry| entry.unwrap().path())
                .collect();
            copies.sort();
            copies
        };

        let mut session = Session::default();
        let mut machine = Machine::new(rom.clone(), saves::battery_saves().unwrap()).unwrap();
        let mut state = window_state(HooksSwitch::Allowed);
        state.hd = hd_layer(&rom, Ruleset::enhanced()).unwrap();
        let mut press = |state: &mut WindowState, machine: &mut Machine, pad: Joypad, wait: u32| {
            for k in 0..4 + wait {
                let pad = if k < 4 { pad } else { Joypad::default() };
                run_frames(state, machine, &mut session, None, pad, &mut NullAudio, 1).unwrap();
                let bags = Sidecar::from_bytes(&on_disk("ssd.bag")).unwrap();
                let bag = bags.bag_for(SLOT as u8, checksum(&on_disk("ssd.sav")));
                assert_eq!(bag.map(Bag::units), Some(5), "frame {}", machine.frame_count());
            }
        };
        let none = Joypad::default();
        let (start, right) = (Joypad { start: true, ..none }, Joypad { right: true, ..none });
        let (down, a) = (Joypad { down: true, ..none }, Joypad { a: true, ..none });
        // The title's menu (its cursor is at $82, $FF on Continue), the slot, "Load game?".
        let mut presses = 0;
        while machine.wram()[0x82] != 0xFF {
            assert!(presses < 40, "the title's menu is reached");
            let first = presses % 2 == 1 && machine.frame_count() < 1_600;
            press(&mut state, &mut machine, if first { start } else { right }, 156);
            presses += 1;
        }
        press(&mut state, &mut machine, start, 156);
        for _ in 0..SLOT {
            press(&mut state, &mut machine, down, 30);
        }
        press(&mut state, &mut machine, a, 180);
        press(&mut state, &mut machine, a, 200);
        assert_eq!(state.hd.as_ref().unwrap().bag().map(Bag::units), Some(5));
        assert!(copies().is_empty(), "nothing was saved");
        // Menu > Save, over the same slot.
        let mut keys = vec![ssd_menus::Key::Down; 4];
        keys.push(ssd_menus::Key::Confirm);
        keys.extend(keys.clone());
        keys.extend([ssd_menus::Key::Down; SLOT]);
        keys.extend([ssd_menus::Key::Confirm, ssd_menus::Key::Left, ssd_menus::Key::Confirm]);
        press(&mut state, &mut machine, a, 60);
        for key in keys {
            state.hd.as_mut().unwrap().key(key, machine.wram());
            press(&mut state, &mut machine, none, 40);
        }
        press(&mut state, &mut machine, none, 200);
        let second = machine.sram().unwrap().to_vec();
        assert_ne!(checksum(&second), checksum(&first), "the game saved");
        assert_eq!(on_disk("ssd.sav"), second);
        let kept = copies();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read(kept[0].join("ssd.sav")).unwrap(), first);
        assert_eq!(std::fs::read(kept[0].join("ssd.bag")).unwrap(), bags.to_bytes());
        flush_after(&mut machine, Ok(())).unwrap();

        // The same folder in Classic: the cartridge has another save, which the core hands over within half a second.
        let bags = on_disk("ssd.bag");
        let mut machine = Machine::new(rom, saves::battery_saves().unwrap()).unwrap();
        let mut state = window_state(HooksSwitch::Allowed);
        machine.write_sram(0, &first).unwrap();
        press(&mut state, &mut machine, none, 40);
        assert_eq!(on_disk("ssd.sav"), first);
        assert_eq!(on_disk("ssd.bag"), bags, "Classic leaves the files beside the save");
        let kept = copies();
        assert_eq!(kept.len(), 2, "one save, one copy");
        assert_eq!(std::fs::read(kept[1].join("ssd.sav")).unwrap(), second);
        assert_eq!(std::fs::read(kept[1].join("ssd.bag")).unwrap(), bags);
        no_more_persisting();
    }

    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-app -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn state_files_round_trip_and_corrupt_files_are_rejected() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let mut machine = new_machine(rom, None, &mut Session::default()).unwrap();
        for _ in 0..30 {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }

        let path = write_slot(2, &machine.save_state(), None).unwrap();
        assert_eq!(path, hotkeys::state_path(2));
        assert!(path.exists());
        assert!(!path.with_extension("ssdstate.tmp").exists(), "temp file is renamed away");
        for _ in 0..30 {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        assert_eq!(machine.frame_count(), 60);
        load_state(&mut machine, 2).unwrap();
        assert_eq!(machine.frame_count(), 30, "the loaded state rewinds the machine");

        std::fs::write(hotkeys::state_path(3), [0xA5_u8; 4096]).unwrap();
        assert!(load_state(&mut machine, 3).is_err(), "corrupt state is rejected");
        assert!(load_state(&mut machine, 4).is_err(), "missing state is an error, not a panic");
        // A chapter's state, with its battery save, is the chapter's own: the main game never sees it, nor the reverse.
        let dir = paths::saves_dir().join("chapters").join("c1");
        crate::chapter::configure(Some(crate::chapter::Session {
            id: "c1".to_owned(),
            dir: dir.clone(),
            sram: None,
            mods: None,
            bag: None,
            replace: false,
            returned: None,
        }));
        assert!(load_state(&mut machine, 2).is_err(), "the main game's state is not the chapter's");
        let chapters = write_slot(5, &machine.save_state(), None).unwrap();
        assert_eq!(chapters, dir.join("states").join("slot5.ssdstate"));
        crate::chapter::configure(None);
        assert!(load_state(&mut machine, 5).is_err(), "a chapter's state is not the main game's");
        assert!(!paths::states_dir().join("slot5.ssdstate").exists());
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap(); // machine still usable
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    /// One window frame as `windowed_loop` runs it: the joypad's edges are the HD's keys (`hd::keys_pressed`), then
    /// the frames run with the joypad held.
    #[allow(clippy::too_many_arguments)]
    fn window_step(
        state: &mut WindowState,
        machine: &mut Machine,
        session: &mut Session,
        env: &Env<'_>,
        audio: &mut audio::Audio,
        frames: u32,
        pad: Joypad,
        previous: &mut Joypad,
    ) {
        if let Some(hd) = state.hd.as_mut() {
            for key in hd::keys_pressed(*previous, pad) {
                hd.key(key, machine.wram());
            }
        }
        *previous = pad;
        window_frames(state, machine, session, env, pad, audio, frames).unwrap();
    }

    #[test]
    #[ignore = "needs SSD_ROM_PATH and the reference replays (.work/replays)"]
    fn loading_a_field_state_shows_the_map_wide_on_the_first_frame() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        paths::set_persistent(false);
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let replay =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.work/replays/menus.ssdreplay");
        let ruleset = Ruleset::enhanced();
        let env = Env { rom: &rom, switch: None, verify: None };
        let mut session = Session::new(Some(&replay), None, &rom).unwrap();
        enhanced_session(&mut session, ruleset).unwrap();
        let mut machine = new_machine(rom.clone(), None, &mut session).unwrap();
        let mut state = window_state(HooksSwitch::Allowed);
        state.hd = hd_layer(&rom, ruleset).unwrap();
        state.scaled = Some(HdOptions { scale: 2, look: ssd_hd::Look::Crisp });
        let idle = Joypad::default();
        let mut audio = audio::Audio::muted();
        let start = machine.save_state();
        // The field before take-off in the menus replay.
        run_frames(&mut state, &mut machine, &mut session, None, idle, &mut audio, 3700).unwrap();
        session.stop_playback();
        apply_controls(PanelAction::SaveState, &mut state, &mut machine, &env);
        for speed in [1, 2] {
            machine.load_state(&start).unwrap();
            window_frames(&mut state, &mut machine, &mut session, &env, idle, &mut audio, 1)
                .unwrap();
            apply_controls(PanelAction::LoadState, &mut state, &mut machine, &env);
            assert_eq!(machine.frame_count(), 3700);
            window_frames(&mut state, &mut machine, &mut session, &env, idle, &mut audio, speed)
                .unwrap();
            let view = current_hd_view(state.hd_view.as_ref(), &machine).unwrap();
            assert_eq!(view.picture.scene, ssd_hd::world::Scene::Field);
        }
    }

    /// Latency Smooth and the PPU's pixels left undrawn, on the window's own frame path with the real game: the work
    /// RAM is the same as with the pixels drawn, the picture of each frame is the one the pixels-drawn run shows, and
    /// Smooth shows it one window frame later (the first twice: it has nothing before it) and drops none.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn smooth_latency_shows_the_same_pictures_one_window_frame_late_with_the_pixels_undrawn() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let ruleset = Ruleset::enhanced();
        let env = Env { rom: &rom, switch: None, verify: None };
        let options = HdOptions { scale: 2, look: ssd_hd::Look::Crisp };
        // The pictures on show after each window frame, whether the last frame left the pixels undrawn, the work RAM
        let run = |smooth: bool, drawn: bool| -> (Vec<u32>, bool, Vec<u8>) {
            let mut audio = audio::Audio::muted();
            let mut session = Session::default();
            let mut machine = new_machine(rom.clone(), None, &mut session).unwrap();
            let mut state = window_state(HooksSwitch::Allowed);
            state.hd = hd_layer(&rom, ruleset).unwrap();
            state.scaled = Some(options);
            state.video.smooth = smooth;
            if drawn {
                state.compose_hold = u32::MAX;
            }
            machine.set_line_log(true);
            let mut previous = Joypad::default();
            let mut shown = Vec::new();
            for _ in 0..300 {
                window_step(
                    &mut state,
                    &mut machine,
                    &mut session,
                    &env,
                    &mut audio,
                    1,
                    Joypad::default(),
                    &mut previous,
                );
                let (frame, view) = state.hd_view.as_ref().expect("a picture is on show");
                assert_eq!(*frame, machine.frame_count(), "and it is the machine's frame");
                shown.push(ssd_rom::crc32(&view.picture.picture.rgba));
            }
            let result = (shown, state.ppu_stale, machine.wram().to_vec());
            // Until the first frame after a load, a paused window shows the pixels in the state.
            let picture = ssd_hd::Renderer::new().render(machine.frame_log().unwrap()).unwrap();
            state.controls.paused = true;
            apply_controls(PanelAction::SaveState, &mut state, &mut machine, &env);
            apply_controls(PanelAction::LoadState, &mut state, &mut machine, &env);
            assert!(state.hd_view.is_none(), "a load drops the old view");
            assert!(machine.frame().pixels == picture.pixels, "the state has the saved picture");
            result
        };
        let (reference, stale, wram) = run(false, true);
        assert!(!stale, "the reference draws the pixels");
        assert!(reference.windows(2).any(|pair| pair[0] != pair[1]), "the pictures change");
        let (low, stale, low_wram) = run(false, false);
        assert!(stale, "the PPU's pixels are left undrawn");
        assert_eq!(low, reference, "and the pictures are the same");
        assert_eq!(low_wram, wram, "and so is the game");
        let (smooth, stale, smooth_wram) = run(true, false);
        assert!(stale);
        assert_eq!(smooth_wram, wram);
        assert_eq!(smooth[0], reference[0]);
        for (n, picture) in smooth.iter().enumerate().skip(1) {
            assert_eq!(*picture, reference[n - 1], "window frame {n} shows the frame before it");
        }
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    /// Latency Smooth keeps the last picture for one window frame when it starts again after a menu. That picture has the
    /// original's windows under the HD screen, so the first frame with nothing over it shows its own picture: here at the
    /// end of a take-off, where the windows flashed (#46).
    #[test]
    #[ignore = "needs SSD_ROM_PATH and the reference replays (.work/replays)"]
    fn the_first_frame_after_an_hd_screen_shows_its_own_picture_in_smooth_latency_too() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let replay =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.work/replays/menus.ssdreplay");
        let ruleset = Ruleset::enhanced();
        let env = Env { rom: &rom, switch: None, verify: None };
        // The picture on show and whether an HD screen is over it, after each window frame of a take-off
        let run = |smooth: bool| -> Vec<(u32, bool)> {
            let mut session = Session::new(Some(replay.as_path()), None, &rom).unwrap();
            enhanced_session(&mut session, ruleset).unwrap();
            let mut machine = new_machine(rom.clone(), None, &mut session).unwrap();
            let mut state = WindowState::new(Controls::new(
                HooksArg::Original,
                HooksSwitch::Allowed,
                false,
                false,
            ));
            state.hd = hd_layer(&rom, ruleset).unwrap();
            state.hd.as_mut().unwrap().set_replaying();
            state.scaled = Some(HdOptions { scale: 2, look: ssd_hd::Look::Crisp });
            state.video.smooth = smooth;
            machine.set_line_log(true);
            while machine.frame_count() < 3700 {
                let idle = Joypad::default();
                snapshot_frames(1, idle, &mut state, &mut machine, &mut session, &env).unwrap();
            }
            session.stop_playback();
            state.hd.as_mut().unwrap().open();
            run_hd_choice(&mut state, &mut machine, &mut session).unwrap();
            // The command menu paints its own backdrop. Its second frame reuses the hidden picture.
            let mut audio = audio::Audio::muted();
            let idle = Joypad::default();
            window_frames(&mut state, &mut machine, &mut session, &env, idle, &mut audio, 1)
                .unwrap();
            let hidden = state.hd_view.as_ref().unwrap().1.serial;
            window_frames(&mut state, &mut machine, &mut session, &env, idle, &mut audio, 1)
                .unwrap();
            assert_eq!(current_hd_view(state.hd_view.as_ref(), &machine).unwrap().serial, hidden);
            for key in [ssd_menus::Key::Down, ssd_menus::Key::Down, ssd_menus::Key::Confirm] {
                state.hd.as_mut().unwrap().key(key, machine.wram());
            }
            let mut shown = Vec::new();
            for _ in 0..120 {
                window_frames(&mut state, &mut machine, &mut session, &env, idle, &mut audio, 1)
                    .unwrap();
                let (_, view) = state.hd_view.as_ref().expect("a picture is on show");
                shown.push((ssd_rom::crc32(&view.picture.picture.rgba), state.covered));
            }
            shown
        };
        let (low, smooth) = (run(false), run(true));
        let free =
            smooth.windows(2).position(|pair| pair[0].1 && !pair[1].1).expect("the take-off ends")
                + 1;
        assert_eq!(smooth[free], low[free], "the first free frame shows its own picture");
        assert_ne!(smooth[free].0, smooth[free - 1].0, "not the one with the windows");
        assert!(smooth[free..].iter().all(|(_, covered)| !covered), "and nothing comes back");
    }

    /// A menu's presses behind the curtain run without the PPU's pixels (#41, the stutter of the Cards screen on the
    /// world map), and end on the same work RAM and the same picture as with them drawn.
    #[test]
    #[ignore = "needs SSD_ROM_PATH and the reference replays (.work/replays)"]
    fn a_menus_hidden_presses_leave_the_pixels_undrawn_and_change_nothing() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let replay =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.work/replays/wander.ssdreplay");
        let ruleset = Ruleset::enhanced();
        let env = Env { rom: &rom, switch: None, verify: None };
        let run = |drawn: bool| {
            let mut session = Session::new(Some(replay.as_path()), None, &rom).unwrap();
            enhanced_session(&mut session, ruleset).unwrap();
            let mut machine = new_machine(rom.clone(), None, &mut session).unwrap();
            let mut state = WindowState::new(Controls::new(
                HooksArg::Original,
                HooksSwitch::Allowed,
                false,
                false,
            ));
            state.hd = hd_layer(&rom, ruleset).unwrap();
            state.hd.as_mut().unwrap().set_replaying();
            state.scaled = Some(HdOptions { scale: 2, look: ssd_hd::Look::Crisp });
            machine.set_line_log(true);
            let mut audio = audio::Audio::muted();
            let mut previous = Joypad::default();
            let mut step =
                |state: &mut WindowState, machine: &mut Machine, session: &mut Session| {
                    let idle = Joypad::default();
                    window_step(state, machine, session, &env, &mut audio, 1, idle, &mut previous);
                };
            // Goku flies over the world map.
            while machine.frame_count() < 4000 {
                step(&mut state, &mut machine, &mut session);
            }
            let mut session = Session::default();
            for _ in 0..30 {
                step(&mut state, &mut machine, &mut session);
            }
            if drawn {
                state.compose_hold = u32::MAX;
            }
            state.hd.as_mut().unwrap().open();
            let mut undrawn = 0;
            let mut windows = 0;
            loop {
                step(&mut state, &mut machine, &mut session);
                windows += 1;
                if !state.hd.as_ref().is_some_and(Hd::busy) {
                    break;
                }
                assert!(windows < 100, "the menu opens");
                undrawn += u32::from(state.ppu_stale);
            }
            let (_, view) = state.hd_view.as_ref().expect("a picture is on show");
            let picture = ssd_rom::crc32(&view.picture.picture.rgba);
            let opened = (undrawn, windows, picture, machine.wram().to_vec());

            // Start the Menu choice with this refresh's time already spent.
            let hidden = view.serial;
            for key in [ssd_menus::Key::Up, ssd_menus::Key::Confirm] {
                state.hd.as_mut().unwrap().key(key, machine.wram());
            }
            state.real_time = true;
            state.stages.emulate = Duration::from_secs(1);
            let before = machine.frame_count();
            step(&mut state, &mut machine, &mut session);
            assert_eq!(machine.frame_count(), before + 1, "make progress and yield to the window");
            assert_eq!(current_hd_view(state.hd_view.as_ref(), &machine).unwrap().serial, hidden);
            opened
        };
        let (undrawn, windows, picture, wram) = run(true);
        assert_eq!(undrawn, 0, "the reference draws every frame");
        assert!(windows > 1, "the presses take more than one window frame");
        let (undrawn, hidden_windows, hidden_picture, hidden_wram) = run(false);
        assert_eq!(undrawn, windows - 1, "every window frame of the presses");
        assert_eq!((hidden_windows, hidden_picture), (windows, picture));
        assert_eq!(hidden_wram, wram);
    }

    /// Turbo on the window's own frame path with the real game: a held A reaches the game as the pulse the turbo makes
    /// (`turbo::Turbo`, 20 a second here), and the same pulse fed to a bare machine gives the same work RAM, which a
    /// held A without turbo does not. The ROM stands in for the ki training, which needs a save no copy of ours
    /// reaches; a recording keeps the pad `Session::run` is given, which is this one (a live Enhanced run cannot
    /// record: its cheat hooks are refused by the recorder, as before).
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn a_held_a_with_turbo_reaches_the_game_as_the_pulse() {
        use ssd_menus::options::controls::{TURBO_MODE, TURBO_RATE};
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let ruleset = Ruleset::enhanced();
        let env = Env { rom: &rom, switch: None, verify: None };
        let mut audio = audio::Audio::muted();
        let held = Joypad { a: true, ..Joypad::default() };
        let frames = 600_u64;

        let mut session = Session::default();
        let mut machine = new_machine(rom.clone(), None, &mut session).unwrap();
        let mut state =
            WindowState::new(Controls::new(HooksArg::Original, HooksSwitch::Allowed, false, false));
        state.hd = hd_layer(&rom, ruleset).unwrap();
        {
            let values = state.hd.as_mut().unwrap().pc_options_mut();
            values.set(TURBO_MODE, 1);
            values.set(TURBO_RATE, 1);
        }
        let mut previous = Joypad::default();
        for _ in 0..frames {
            window_step(
                &mut state,
                &mut machine,
                &mut session,
                &env,
                &mut audio,
                1,
                held,
                &mut previous,
            );
        }

        // The same game fed the pulse straight, and fed the held A without turbo.
        let run = |pad_of: &mut dyn FnMut() -> Joypad| {
            let mut machine =
                Machine::new(rom.clone(), Box::new(ssd_oracle::MemorySaveStore::default()))
                    .unwrap();
            for _ in 0..frames {
                machine.run_frame(pad_of(), &mut NullAudio).unwrap();
            }
            machine.wram().to_vec()
        };
        let mut turbo = crate::turbo::Turbo::default();
        let settings = crate::turbo::Settings { buttons: crate::turbo::Buttons::A, rate: 20 };
        let pulsed = run(&mut || turbo.step(settings, held));
        let plain = run(&mut || held);
        assert_eq!(machine.wram(), pulsed.as_slice(), "the window path feeds the turbo's pulse");
        assert_ne!(pulsed, plain, "and the pulse is not a held A to the game");
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    /// The player's presses through the window's own frame path, as the window loop gives them. The replay plays to
    /// `MENU_FRAME` (on foot, no menu open: frame 3700 of `menus.ssdreplay`, the default). Then each press of
    /// `MENU_SEQ` (comma separated: a, b, up, down, or - for none) is held for six window frames, and the frames run
    /// until the HD's choice ends; the first `a` opens the original's command window, which the HD follows. The last
    /// press must reach `MENU_EXPECT` (command, menu or items). `MENU_FRAMES` is the emulated frames per window frame
    /// (1 at normal speed, 4 the fast-forward), `MENU_REPLAY` the replay in `.work/replays`, `MENU_HOOKS=rust` runs the
    /// routines in Rust (the shipped game).
    #[test]
    #[ignore = "needs SSD_ROM_PATH and the reference replays (.work/replays)"]
    fn the_players_presses_reach_the_sub_menu_on_the_window_frame_path() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let name = std::env::var("MENU_REPLAY").unwrap_or_else(|_| "menus.ssdreplay".to_owned());
        let replay = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.work/replays").join(name);
        let until: u64 =
            std::env::var("MENU_FRAME").ok().and_then(|value| value.parse().ok()).unwrap_or(3700);
        let frames: u32 =
            std::env::var("MENU_FRAMES").ok().and_then(|value| value.parse().ok()).unwrap_or(1);
        let sequence =
            std::env::var("MENU_SEQ").unwrap_or_else(|_| "a,down,down,down,down,a".to_owned());
        let want = match std::env::var("MENU_EXPECT").unwrap_or_default().as_str() {
            "command" => Screen::Command,
            "items" => Screen::Items,
            _ => Screen::Menu,
        };
        let hooks_arg = if std::env::var("MENU_HOOKS").is_ok_and(|value| value == "rust") {
            HooksArg::Rust
        } else {
            HooksArg::Original
        };
        let ruleset = Ruleset::enhanced();
        let mut session = Session::new(Some(replay.as_path()), None, &rom).unwrap();
        enhanced_session(&mut session, ruleset).unwrap();
        let hooks = crate::hook_setup::prepare(hooks_arg, None, None).unwrap();
        let switch = HookSwitch::load(None, None).ok();
        let mut machine = new_machine(rom.clone(), hooks.as_ref(), &mut session).unwrap();
        let mut state =
            WindowState::new(Controls::new(hooks_arg, HooksSwitch::Allowed, false, false));
        state.hd = hd_layer(&rom, ruleset).unwrap();
        if let Some(hd) = state.hd.as_mut() {
            hd.set_replaying();
        }
        state.scaled = Some(HdOptions { scale: 4, look: ssd_hd::Look::default() });
        let env = Env { rom: &rom, switch: switch.as_ref(), verify: None };
        let mut audio = audio::Audio::muted();
        let idle = Joypad::default();
        let mut previous = Joypad::default();
        while machine.frame_count() < until && !session.playback_over(&machine) {
            window_step(
                &mut state,
                &mut machine,
                &mut session,
                &env,
                &mut audio,
                1,
                idle,
                &mut previous,
            );
        }
        session.stop_playback();
        for token in sequence.split(',').map(str::trim) {
            let pad = match token {
                "a" => Joypad { a: true, ..Joypad::default() },
                "b" => Joypad { b: true, ..Joypad::default() },
                "up" => Joypad { up: true, ..Joypad::default() },
                "down" => Joypad { down: true, ..Joypad::default() },
                "-" => idle,
                other => panic!("MENU_SEQ: no press named {other}"),
            };
            for _ in 0..6 {
                window_step(
                    &mut state,
                    &mut machine,
                    &mut session,
                    &env,
                    &mut audio,
                    frames,
                    pad,
                    &mut previous,
                );
            }
            for _ in 0..12 {
                window_step(
                    &mut state,
                    &mut machine,
                    &mut session,
                    &env,
                    &mut audio,
                    frames,
                    idle,
                    &mut previous,
                );
            }
            for _ in 0..20_000 {
                if !state.hd.as_ref().unwrap().busy() {
                    break;
                }
                window_step(
                    &mut state,
                    &mut machine,
                    &mut session,
                    &env,
                    &mut audio,
                    frames,
                    idle,
                    &mut previous,
                );
            }
            let driver = state.hd.as_ref().unwrap().driver();
            eprintln!(
                "press {token}: frame {} curtain {:?} screen {:?} outcome {:?}",
                machine.frame_count(),
                driver.curtain(),
                driver.nav().screen(),
                driver.last_outcome()
            );
        }
        for _ in 0..30 {
            window_step(
                &mut state,
                &mut machine,
                &mut session,
                &env,
                &mut audio,
                frames,
                idle,
                &mut previous,
            );
        }
        let driver = state.hd.as_ref().unwrap().driver();
        assert!(
            driver.curtain() == Curtain::Up && driver.nav().screen() == want,
            "the last press did not reach {want:?}"
        );
    }

    #[test]
    fn swallow_hd_buttons_masks_held_a_across_turbo_until_physical_release() {
        let mut state =
            WindowState::new(Controls::new(HooksArg::Original, HooksSwitch::Allowed, false, false));
        state.hd = Some(Hd::for_test());
        let hd = state.hd.as_mut().unwrap();
        hd.pc_options_mut().set(ssd_menus::options::controls::TURBO_MODE, 1); // Turbo A
        hd.open();
        assert!(hd.busy());

        let held_a = Joypad { a: true, ..Joypad::default() };
        // While the HD plan runs, physical A is latched and masked before turbo sees it.
        let masked = swallow_hd_buttons(&mut state, held_a);
        assert!(!masked.a);
        assert!(state.hd_swallow_a);

        // Even if the plan ends (curtain lifted/down) while A is still physically held, keep masking.
        state.hd.as_mut().unwrap().reset();
        for _ in 0..10 {
            let out = swallow_hd_buttons(&mut state, held_a);
            let settings = crate::turbo::Settings::from_values(
                &state.hd.as_ref().unwrap().driver().options().pc,
            );
            let pulsed = state.turbo.step(settings, out);
            assert!(!pulsed.a, "turbo must not pulse A before physical release");
        }

        // Physical release clears the swallow latch so the next press passes through to turbo.
        let _ = swallow_hd_buttons(&mut state, Joypad::default());
        assert!(!state.hd_swallow_a);
        let next_press = swallow_hd_buttons(&mut state, held_a);
        assert!(next_press.a);
    }

    #[test]
    fn swallow_hd_buttons_masks_held_b_across_turbo_and_idle_curtain_up() {
        let mut state =
            WindowState::new(Controls::new(HooksArg::Original, HooksSwitch::Allowed, false, false));
        state.hd = Some(Hd::for_test());
        {
            let hd = state.hd.as_mut().unwrap();
            hd.pc_options_mut().set(ssd_menus::options::controls::TURBO_MODE, 2); // Turbo A+B
            // Advance open() until the menu reaches Curtain::Up with no running plan (!hd.busy()).
            hd.open();
            let mut wram = vec![0_u8; 0x2_0000];
            for _ in 0..200 {
                let frame = hd.frame(&wram, None, Joypad::default());
                if frame.pad.a {
                    wram[(ssd_game::data::FIELD_STATE - 0x7E_0000) as usize] = 1;
                    wram[(ssd_game::data::MENU_DRAW_DONE - 0x7E_0000) as usize] = 0x80;
                }
                if hd.driver().curtain() == Curtain::Up && !hd.busy() {
                    break;
                }
            }
            assert_eq!(hd.driver().curtain(), Curtain::Up);
            assert!(!hd.busy());
        }

        let held_b = Joypad { b: true, ..Joypad::default() };
        // Curtain::Up alone (even when !hd.busy()) latches and masks held B.
        let masked = swallow_hd_buttons(&mut state, held_b);
        assert!(!masked.b);
        assert!(state.hd_swallow_b);

        // Dropping back to Curtain::Down while B stays physically held keeps Turbo A+B masked.
        state.hd.as_mut().unwrap().reset();
        for _ in 0..10 {
            let out = swallow_hd_buttons(&mut state, held_b);
            let settings = crate::turbo::Settings::from_values(
                &state.hd.as_ref().unwrap().driver().options().pc,
            );
            let pulsed = state.turbo.step(settings, out);
            assert!(!pulsed.b, "turbo must not pulse B before physical release");
        }

        // Physical release clears the swallow latch so the next B press passes through.
        let _ = swallow_hd_buttons(&mut state, Joypad::default());
        assert!(!state.hd_swallow_b);
        let next_press = swallow_hd_buttons(&mut state, held_b);
        assert!(next_press.b);
    }

    #[test]
    fn swallow_hd_buttons_passes_the_pad_through_when_there_is_no_hd_layer() {
        // Classic has no HD layer: its joypad goes through untouched, and no latch is left from an earlier run.
        let mut state =
            WindowState::new(Controls::new(HooksArg::Original, HooksSwitch::Allowed, false, false));
        assert!(state.hd.is_none());
        state.hd_swallow_a = true;
        state.hd_swallow_b = true;
        let held = Joypad { a: true, b: true, up: true, start: true, ..Joypad::default() };
        assert_eq!(swallow_hd_buttons(&mut state, held), held, "the pad is as it was");
        assert!(!state.hd_swallow_a && !state.hd_swallow_b, "a latch of another run is cleared");
        assert_eq!(swallow_hd_buttons(&mut state, Joypad::default()), Joypad::default());
    }
}
