//! The start of a run on screen. Before the game's first frame the run reads its data packs, checks them, builds their
//! image, unpacks their art and may install the HD pack: with a large story pack that is tens of seconds on a PC and
//! more on a phone. A windowed run does that work on a thread of its own and, when it is not over almost at once, shows
//! the step it is at; what could not be loaded is said on the same screen, which waits for the player. A start that
//! fails says why in a message box (see [`failed`]). A run that does not persist (headless, a snapshot, a replay, a
//! benchmark) does the work on the calling thread and shows nothing.

use crate::egui_input::InputAdapter;
use crate::video::Video;
use sdl3::event::{Event, WindowEvent};
use sdl3::gamepad::Button;
use sdl3::keyboard::Scancode;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A start whose work is over within this time shows no screen.
const QUICK: Duration = Duration::from_millis(400);
/// A notice takes no press for this long, so a press made while the game loaded does not dismiss it unread.
const NOTICE_DEAF: Duration = Duration::from_millis(600);

/// The step the work is at, and how far it is, when it knows.
static STEP: Mutex<(String, Option<u8>)> = Mutex::new((String::new(), None));

/// Says what the start is doing now: on the loading screen and, once per step, in the log.
pub fn step(text: &str, percent: Option<u8>) {
    let mut step = STEP.lock().unwrap_or_else(PoisonError::into_inner);
    if step.0 != text {
        log::info!("start: {text}");
        text.clone_into(&mut step.0);
    }
    step.1 = percent;
}

/// How far the step under way is, when it knows.
pub fn percent() -> Option<u8> {
    current().1
}

fn current() -> (String, Option<u8>) {
    STEP.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// A start that failed: `message` on stderr (the log on Android) and, in a windowed run (`windowed`), in a message box,
/// so the game never just closes or stays black.
pub fn failed(windowed: bool, message: &str) {
    // Android's stderr is the log already (`android.rs`).
    if !cfg!(target_os = "android") {
        crate::logger::file_only(log::Level::Error, message);
    }
    eprintln!("{message}");
    if windowed {
        let _ = sdl3::messagebox::show_simple_message_box(
            sdl3::messagebox::MessageBoxFlag::ERROR,
            crate::TITLE,
            message,
            None,
        );
    }
}

/// Does `work`, the loading of a run, and returns what it made; `None` when the player closed the window meanwhile. In a
/// windowed run the screen shows the steps (see [`step`]), then the lines `notice` finds in the result, until the player
/// presses Continue. A screen that cannot be opened or drawn does not stop the start.
///
/// # Errors
///
/// The work panicked, or its thread could not be started.
pub fn run<T: Send + 'static>(
    windowed: bool,
    work: impl FnOnce() -> T + Send + 'static,
    notice: impl FnOnce(&T) -> Option<String>,
) -> anyhow::Result<Option<T>> {
    if !windowed {
        return Ok(Some(work()));
    }
    // Keep the startup check aware of a pause even before the loading window can open.
    #[cfg(target_os = "android")]
    let events = sdl3::init().and_then(|sdl| sdl.event()).ok();
    #[cfg(target_os = "android")]
    let _opening = events
        .as_ref()
        .map(|events| events.add_event_watch(crate::android_lifecycle::startup_event));
    step("Starting...", None);
    let started = Instant::now();
    let worker = std::thread::Builder::new().name("start".to_owned()).spawn(work)?;
    while !worker.is_finished() && started.elapsed() < QUICK {
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut screen = None;
    if !worker.is_finished() {
        screen = Screen::open();
        // With the work done, an app still in the background (Android) waits here: the run would take the state kept
        // from the last kill, and the events that keep it again have been taken by this screen.
        while !worker.is_finished() || screen.as_ref().is_some_and(|screen| screen.background) {
            let Some(shown) = screen.as_mut() else {
                std::thread::sleep(Duration::from_millis(30));
                continue;
            };
            let (text, percent) = current();
            let seconds = started.elapsed().as_secs_f32();
            match shown.frame(|ui| progress(ui, &text, percent, seconds)) {
                Ok(Frame::Quit) => return Ok(None),
                Ok(Frame::Drawn { .. }) => {}
                Err(error) => {
                    log::warn!("the loading screen cannot be drawn: {error:#}");
                    screen = None;
                }
            }
        }
    }
    let result = worker.join().map_err(|panic| anyhow::anyhow!("{}", panic_text(&*panic)))?;
    log::info!("start: loaded in {:.1} s", started.elapsed().as_secs_f32());
    if let Some(lines) = notice(&result) {
        log::warn!("start: {lines}");
        if screen.is_none() {
            screen = Screen::open();
        }
        if let Some(screen) = screen.as_mut()
            && !screen.wait(NOT_LOADED, &lines, None)
        {
            return Ok(None);
        }
    }
    Ok(Some(result))
}

/// The title of the page that says what a start left out.
const NOT_LOADED: &str = "Not everything could be loaded";

/// Before the loading of a windowed run: says that the session before this one did not end well, where its log is
/// (`log`) and how to report it. A screen that cannot be opened says nothing. `false` when the player closed the window.
pub fn tell_trouble(log: &std::path::Path) -> bool {
    let Some(mut screen) = Screen::open() else { return true };
    let (label, how) = if cfg!(target_os = "android") {
        ("Share log", "Use \"Share log\" to send the file".to_owned())
    } else {
        ("Open log folder", format!("Attach the file {}", log.display()))
    };
    let lines = format!(
        "The game stopped on an error, or did not get to its title screen.\n{how} with a bug report at \
         {}.",
        crate::logger::ISSUES
    );
    screen.wait(
        "The last session did not end well",
        &lines,
        Some((label, &mut || crate::logger::show())),
    )
}

/// The words of the page about the saves an earlier Linux build left in `old`, the data folder being `new`: its title
/// and its lines, each a row of `docs/ui-rows.txt`, as `table` has it.
#[cfg(any(target_os = "linux", test))]
fn earlier_saves_words(
    old: &std::path::Path,
    new: &std::path::Path,
    table: Option<&ssd_menus::ui_text::UiText>,
) -> (String, String) {
    let say = |text: String| table.and_then(|table| table.get(&text)).unwrap_or(text);
    let lines = [
        format!("Your earlier saves are in {}", old.display()),
        format!("This version keeps its files in {}", new.display()),
        "To use them, close the game and copy what is in the first folder into the second, or start the game with \
         SSD_DATA_DIR set to the first folder."
            .to_owned(),
        "Nothing was moved or changed. Continue starts without them.".to_owned(),
    ];
    (say("Saves from an earlier version".to_owned()), lines.map(say).join("\n"))
}

/// Linux, before anything of a windowed run is loaded: says where the saves of an earlier version are when this one
/// has none (see [`crate::paths::earlier_saves`]). A screen that cannot be opened leaves it to the log. `false` when
/// the player closed the window.
#[cfg(target_os = "linux")]
pub fn tell_earlier_saves() -> bool {
    let new = crate::paths::data_dir();
    let program =
        std::env::current_exe().ok().and_then(|exe| exe.parent().map(std::path::Path::to_path_buf));
    let places: Vec<_> = std::env::current_dir().ok().into_iter().chain(program).collect();
    let named = std::env::var_os("SSD_DATA_DIR").is_some();
    let Some(old) = crate::paths::earlier_saves(named, &new, &places) else { return true };
    log::warn!(
        "start: saves of an earlier version are in {}, and this one keeps its files in {}: nothing is moved",
        old.display(),
        new.display()
    );
    let values = crate::options::read_settings().unwrap_or_default();
    let table = crate::lang::ui_text(crate::lang::effective(&values));
    let (title, lines) = earlier_saves_words(&old, &new, table.as_deref());
    Screen::open().is_none_or(|mut screen| screen.wait(&title, &lines, None))
}

/// What a panic said.
#[must_use]
pub fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "an unknown error".to_owned())
}

/// One frame of the screen.
enum Frame {
    /// The player closed the window.
    Quit,
    /// Drawn (or skipped, in the background); `confirm` when a key or a pad button confirmed.
    Drawn { confirm: bool },
}

/// The window of the loading screen, closed when dropped.
struct Screen {
    // Dropped in this order: the pads and the pump before the context.
    pads: Vec<sdl3::gamepad::Gamepad>,
    gamepads: Option<sdl3::GamepadSubsystem>,
    video: Video,
    events: sdl3::EventPump,
    input: InputAdapter,
    background: bool,
    _sdl: sdl3::Sdl,
}

impl Screen {
    fn open() -> Option<Self> {
        let open = || -> anyhow::Result<Self> {
            // A tap is a click here, as on the setup screens (the game turns this off for its touch controls).
            sdl3::hint::set("SDL_TOUCH_MOUSE_EVENTS", "1");
            let sdl = sdl3::init()?;
            let video = Video::new(&sdl.video()?, crate::TITLE)?;
            let events = sdl.event_pump()?;
            Ok(Self {
                pads: Vec::new(),
                gamepads: sdl.gamepad().ok(),
                video,
                events,
                input: InputAdapter::default(),
                background: false,
                _sdl: sdl,
            })
        };
        open().inspect_err(|error| log::warn!("no loading screen: {error:#}")).ok()
    }

    /// Takes the events and draws `ui`.
    fn frame(&mut self, ui: impl FnMut(&mut egui::Ui)) -> anyhow::Result<Frame> {
        let mut confirm = false;
        for event in self.events.poll_iter() {
            self.video.handle_event(&mut self.input, &event);
            match event {
                Event::Quit { .. } => return Ok(Frame::Quit),
                Event::KeyDown {
                    scancode: Some(Scancode::Return | Scancode::KpEnter | Scancode::Space),
                    repeat: false,
                    ..
                }
                | Event::GamepadButtonDown {
                    button: Button::South | Button::East | Button::Start,
                    ..
                } => confirm = true,
                Event::GamepadAdded { which, .. } => {
                    if let Some(pad) = self.gamepads.as_ref().and_then(|g| g.open(which).ok()) {
                        self.pads.push(pad);
                    }
                }
                Event::Window {
                    win_event: WindowEvent::Resized(..) | WindowEvent::PixelSizeChanged(..),
                    ..
                } => self.video.handle_resize(),
                #[cfg(target_os = "android")]
                Event::Window { win_event: WindowEvent::FocusLost, .. } if !self.background => {
                    self.background = true;
                    self.video.suspend();
                }
                #[cfg(target_os = "android")]
                Event::Window { win_event: WindowEvent::FocusGained, .. } if self.background => {
                    self.background = false;
                    self.video.resume();
                }
                _ => {}
            }
        }
        if !self.background {
            let mut ui = ui;
            self.video.present(&[], &mut self.input, |root, _| ui(root))?;
        }
        std::thread::sleep(Duration::from_millis(30));
        Ok(Frame::Drawn { confirm })
    }

    /// Shows `title` and `lines` until the player continues; `false` when they close the window. `other` is a second
    /// button and what it does.
    fn wait(
        &mut self,
        title: &str,
        lines: &str,
        mut other: Option<(&str, &mut dyn FnMut())>,
    ) -> bool {
        let shown = Instant::now();
        loop {
            let mut pressed = false;
            let mut asked = false;
            let label = other.as_ref().map(|(label, _)| *label);
            let frame = self.frame(|ui| {
                let (go, second) = notice_page(ui, title, lines, label);
                pressed |= go;
                asked |= second;
            });
            let heard = shown.elapsed() >= NOTICE_DEAF;
            if heard
                && asked
                && let Some((_, act)) = other.as_mut()
            {
                act();
            }
            match frame {
                Ok(Frame::Quit) => return false,
                Ok(Frame::Drawn { confirm }) => {
                    if heard && (confirm || pressed) {
                        return true;
                    }
                }
                Err(error) => {
                    log::warn!("the notice cannot be drawn: {error:#}");
                    return true;
                }
            }
        }
    }
}

const GROUND: egui::Color32 = egui::Color32::from_rgb(0x0B, 0x07, 0x06);
const INK: egui::Color32 = egui::Color32::from_rgb(0xF4, 0xE9, 0xD0);
const ORANGE: egui::Color32 = egui::Color32::from_rgb(0xE8, 0x8A, 0x1E);

/// The size of a letter of the page, for a screen of `area`.
fn unit(area: egui::Rect) -> f32 {
    (area.height() / 24.0).min(area.width() / 36.0).max(8.0)
}

/// Draws `text` centred at `y`, wrapped to most of the screen's width; the height it took.
fn line(
    ui: &egui::Ui,
    area: egui::Rect,
    y: f32,
    size: f32,
    color: egui::Color32,
    text: &str,
) -> f32 {
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        egui::FontId::proportional(size),
        color,
        area.width() * 0.86,
    );
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    let height = galley.size().y;
    ui.painter().galley(egui::pos2(area.center().x, y), galley, color);
    height
}

/// The loading page: the step, and its bar. Without a percent the bar's mark moves, so the screen is seen to be alive.
fn progress(ui: &mut egui::Ui, text: &str, percent: Option<u8>, seconds: f32) {
    let area = ui.available_rect_before_wrap();
    let size = unit(area);
    ui.painter().rect_filled(area, 0.0, GROUND);
    let middle = area.center().y;
    line(ui, area, middle - size * 3.5, size * 1.4, ORANGE, "Loading");
    line(ui, area, middle - size * 1.2, size, INK, text);
    let bar = egui::Rect::from_center_size(
        egui::pos2(area.center().x, middle + size * 1.6),
        egui::vec2(area.width() * 0.6, size * 0.6),
    );
    ui.painter().rect_filled(bar, 2.0, egui::Color32::from_rgb(0x2A, 0x1C, 0x16));
    let fill = match percent {
        Some(percent) => {
            let width = bar.width() * f32::from(percent.min(100)) / 100.0;
            egui::Rect::from_min_size(bar.min, egui::vec2(width, bar.height()))
        }
        None => {
            let width = bar.width() * 0.2;
            let phase = (seconds * 0.6).fract() * 2.0;
            let at = if phase > 1.0 { 2.0 - phase } else { phase };
            let left = bar.min.x + (bar.width() - width) * at;
            egui::Rect::from_min_size(egui::pos2(left, bar.min.y), egui::vec2(width, bar.height()))
        }
    };
    ui.painter().rect_filled(fill, 2.0, ORANGE);
    if seconds > 5.0 {
        let hint = "Large data packs can take a minute or two. Please keep the game open.";
        line(ui, area, middle + size * 3.4, size * 0.75, INK, hint);
    }
    ui.allocate_rect(area, egui::Sense::hover());
}

/// A button of the notice page, centred at `x`; whether it was pressed.
fn button(ui: &mut egui::Ui, area: egui::Rect, x: f32, text: &str, fill: egui::Color32) -> bool {
    let size = unit(area);
    let button = egui::Rect::from_center_size(
        egui::pos2(x, area.max.y - size * 3.0),
        egui::vec2(size * 11.0, size * 2.6),
    );
    ui.painter().rect_filled(button, 6.0, fill);
    ui.painter().text(
        button.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(size),
        GROUND,
    );
    ui.interact(button, egui::Id::new(("start notice", text)), egui::Sense::click()).clicked()
}

/// The notice page: a title, what it says, Continue and the second button `other`; whether each was pressed.
fn notice_page(ui: &mut egui::Ui, title: &str, lines: &str, other: Option<&str>) -> (bool, bool) {
    let area = ui.available_rect_before_wrap();
    let size = unit(area);
    ui.painter().rect_filled(area, 0.0, GROUND);
    let mut y = area.min.y + size * 3.0;
    y += line(ui, area, y, size * 1.3, ORANGE, title) + size;
    line(ui, area, y, size * 0.85, INK, lines);
    let middle = area.center().x;
    let apart = if other.is_some() { size * 6.5 } else { 0.0 };
    let go = button(ui, area, middle + apart, "Continue", ORANGE);
    let second = other.is_some_and(|text| button(ui, area, middle - apart, text, INK));
    ui.allocate_rect(area, egui::Sense::hover());
    (go, second)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::Offscreen;

    #[test]
    fn a_run_without_a_window_does_the_work_at_once_and_shows_no_notice() {
        let answer = run(false, || 7, |_| unreachable!("no notice without a window"));
        assert_eq!(answer.unwrap(), Some(7));
    }

    #[test]
    fn every_line_of_the_page_about_earlier_saves_has_its_row() {
        let rows = include_str!("../../../docs/ui-rows.txt").lines();
        let marked: Vec<_> = rows
            .filter(|row| !row.trim().is_empty() && !row.starts_with('#'))
            .map(|row| format!("{row}\t\u{ab}{row}\u{bb}"))
            .collect();
        let table = ssd_menus::ui_text::UiText::parse(&marked.join("\n"));
        let (old, new) = (std::path::Path::new("/old place"), std::path::Path::new("/new place"));
        let (title, lines) = earlier_saves_words(old, new, Some(&table));
        for line in std::iter::once(title.as_str()).chain(lines.lines()) {
            assert!(line.starts_with('\u{ab}'), "{line:?} has no row");
        }
        assert!(lines.contains("/old place") && lines.contains("/new place"), "{lines}");
        let (_, english) = earlier_saves_words(old, new, None);
        assert!(english.contains("/old place") && english.contains("/new place"), "{english}");
    }

    /// The pages draw offscreen; `SSD_SETUP_PREVIEW_DIR` keeps their pictures.
    #[test]
    fn the_loading_and_notice_pages_draw_offscreen() {
        let Ok(mut offscreen) = Offscreen::new(1280, 590) else { return };
        let mut pictures = Vec::new();
        let old = std::path::Path::new("~/games/dbz-ssd-recompiled");
        let new = std::path::Path::new("~/.local/share/dbz-ssd-recompiled");
        for page in 0..3 {
            let pixels = offscreen
                .draw(&[], |ui, _| {
                    if page == 0 {
                        progress(ui, "Unpacking the art of Story: Trunks...", Some(40), 8.0);
                    } else if page == 1 {
                        let lines = "Story: Trunks was not loaded: the file story.trunks.ssdpack cannot be read.\n\
                                     The game starts without it. Install the pack again from Data packs.";
                        notice_page(ui, NOT_LOADED, lines, Some("Open log folder"));
                    } else {
                        let (title, lines) = earlier_saves_words(old, new, None);
                        notice_page(ui, &title, &lines, None);
                    }
                })
                .expect("the page draws");
            pictures.push(pixels);
        }
        assert_ne!(pictures[0], pictures[1]);
        if let Some(dir) = std::env::var_os("SSD_SETUP_PREVIEW_DIR").map(std::path::PathBuf::from) {
            for (name, pixels) in
                ["loading.png", "notice.png", "earlier-saves.png"].iter().zip(&pictures)
            {
                ssd_hd::png::write_rgba(&dir.join(name), 1280, 590, pixels).unwrap();
            }
        }
    }
}
