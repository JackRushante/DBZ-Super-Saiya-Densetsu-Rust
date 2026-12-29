//! The game's log, always on. A call to `log` puts a line in a bounded queue and returns; a thread of its own writes it
//! to the session's file (`logs/ssd-<date>-<time>.log` of the data folder) and echoes it to stderr (to logcat, tag
//! `ssd`, on Android). A full queue drops the line and counts it: the game never waits for the log. Nothing is logged per
//! frame in normal play.
//!
//! The last [`KEPT`] sessions are kept, each cut to its start and its end when it passes [`CAP`] bytes. A panic is
//! written, with its backtrace, by the hook of [`install`] before the program dies. `logs/session.txt` says how far the
//! last session got, so a start can tell the player that the one before it went wrong (see [`take_trouble`]).
//!
//! `RUST_LOG` takes `level` and `target=level` words; `SSD_LOG=off` turns the log off, `SSD_LOG=1` writes the file in a
//! run that would not (a benchmark, to measure what the log costs).

use log::{Level, LevelFilter, Metadata, Record};
use std::backtrace::Backtrace;
use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The lines that wait for the writer, at most.
const QUEUE: usize = 4096;
/// The size a session's file does not pass.
const CAP: u64 = 3 << 20;
/// What a file cut at [`CAP`] keeps: its start (versions, start-up) and its end.
const HEAD: usize = 64 << 10;
const TAIL: usize = 1 << 20;
/// The sessions kept, the current one included.
const KEPT: usize = 5;
/// The lines kept for the file while it is not open yet.
const EARLY: usize = 500;
/// The file of the logs folder that says how far the last session got.
const SESSION: &str = "session.txt";

enum Item {
    /// Stamped when it was logged, not when it is written.
    Line {
        level: Level,
        stamp: String,
        text: String,
        echo: bool,
    },
    Flush(SyncSender<()>),
}

struct Logger {
    queue: SyncSender<Item>,
    /// Targets (prefixes) and the level each takes; the empty one is the default.
    filters: Vec<(String, LevelFilter)>,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();
static SINK: Mutex<Sink> = Mutex::new(Sink::new());
static DROPPED: AtomicU64 = AtomicU64::new(0);
/// The log of a session before this one that went wrong, until a start says so.
static TROUBLE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Whether the session before this one did not reach its title screen (see [`take_unfinished`]).
static UNFINISHED: AtomicBool = AtomicBool::new(false);
/// The activity and the game can change the session file from different threads.
static STATUS: LazyLock<Mutex<Session>> = LazyLock::new(Mutex::default);

/// Where the lines go: the session's file, once [`open`] has one.
struct Sink {
    file: Option<(File, PathBuf)>,
    written: u64,
    cap: u64,
    /// The lines of before the file was opened.
    early: Vec<String>,
    /// The message of the last line, and how many times it came again.
    last: String,
    repeats: u64,
}

impl Sink {
    const fn new() -> Self {
        Self {
            file: None,
            written: 0,
            cap: CAP,
            early: Vec::new(),
            last: String::new(),
            repeats: 0,
        }
    }

    fn open(&mut self, path: PathBuf) -> std::io::Result<()> {
        let file = File::options().create(true).append(true).open(&path)?;
        self.written = file.metadata()?.len();
        self.file = Some((file, path));
        for line in std::mem::take(&mut self.early) {
            self.raw(&line);
        }
        Ok(())
    }

    /// Writes `text` (a message) as a line stamped `stamp`; a message that comes again is only counted.
    fn line(&mut self, stamp: &str, text: &str) {
        if self.last == text {
            self.repeats += 1;
            return;
        }
        self.repeated();
        text.clone_into(&mut self.last);
        self.raw(&format!("{stamp} {text}"));
    }

    fn repeated(&mut self) {
        let repeats = std::mem::take(&mut self.repeats);
        if repeats > 0 {
            self.raw(&format!("  (the last line came {repeats} more times)"));
        }
    }

    fn raw(&mut self, line: &str) {
        let Some((file, _)) = &mut self.file else {
            if self.early.len() < EARLY {
                self.early.push(line.to_owned());
            }
            return;
        };
        if writeln!(file, "{line}").is_ok() {
            self.written += line.len() as u64 + 1;
        }
        if self.written > self.cap {
            self.cut();
        }
    }

    /// Keeps the start and the end of the file. A file that cannot be rewritten is written no further.
    fn cut(&mut self) {
        let Some((file, path)) = self.file.take() else { return };
        drop(file);
        let rewrite = || -> std::io::Result<()> {
            let all = std::fs::read(&path)?;
            let cap = usize::try_from(self.cap).unwrap_or(usize::MAX);
            let head = HEAD.min(cap / 8);
            let tail = TAIL.min(cap / 2);
            let line_end = |from: usize| {
                all[from..].iter().position(|&b| b == b'\n').map_or(all.len(), |at| from + at + 1)
            };
            let head = line_end(head.min(all.len()));
            let tail = line_end(all.len().saturating_sub(tail)).max(head);
            let mut kept = all[..head].to_vec();
            writeln!(kept, "  ({} bytes of the middle left out)", tail - head)?;
            kept.extend_from_slice(&all[tail..]);
            let part = path.with_extension("part");
            std::fs::write(&part, kept)?;
            std::fs::rename(&part, &path)
        };
        if rewrite().is_ok() {
            let _ = self.open(path);
        }
    }
}

impl log::Log for Logger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= level_of(&self.filters, metadata.target())
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let text = format!("{:5} {}: {}", record.level(), record.target(), record.args());
        self.send(record.level(), text, true);
    }

    fn flush(&self) {
        flush();
    }
}

impl Logger {
    fn send(&self, level: Level, text: String, echo: bool) {
        if self.queue.try_send(Item::Line { level, stamp: stamp(), text, echo }).is_err() {
            DROPPED.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn level_of(filters: &[(String, LevelFilter)], target: &str) -> LevelFilter {
    filters
        .iter()
        .filter(|(prefix, _)| target.starts_with(prefix.as_str()))
        .max_by_key(|(prefix, _)| prefix.len())
        .map_or(LevelFilter::Info, |&(_, level)| level)
}

/// The levels of `RUST_LOG`'s words over the defaults: everything at `info`, the graphics libraries at `warn`.
fn filters(words: &str) -> Vec<(String, LevelFilter)> {
    let mut filters: Vec<(String, LevelFilter)> =
        [("", LevelFilter::Info), ("wgpu", LevelFilter::Warn), ("naga", LevelFilter::Warn)]
            .map(|(target, level)| (target.to_owned(), level))
            .to_vec();
    for word in words.split(',').map(str::trim) {
        let (target, level) = word.split_once('=').unwrap_or(("", word));
        let Ok(level) = level.parse() else { continue };
        if target.is_empty() {
            filters.clear();
        }
        filters.retain(|(known, _)| known != target);
        filters.push((target.to_owned(), level));
    }
    filters
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The time of day, UTC, as a line is stamped.
fn stamp() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let day = now.as_secs() % 86_400;
    format!("{:02}:{:02}:{:02}.{:03}", day / 3600, day / 60 % 60, day % 60, now.subsec_millis())
}

/// Starts the log and the panic hook; safe to call again.
pub fn install() {
    let mut first = false;
    let logger = LOGGER.get_or_init(|| {
        first = true;
        let (queue, items) = sync_channel(QUEUE);
        // Without its thread the queue fills and the lines are dropped: the game runs all the same.
        let _ = std::thread::Builder::new().name("log".to_owned()).spawn(move || write(&items));
        let mut filters = filters(&std::env::var("RUST_LOG").unwrap_or_default());
        if std::env::var("SSD_LOG").is_ok_and(|v| v == "off") {
            filters = vec![(String::new(), LevelFilter::Off)];
        }
        Logger { queue, filters }
    });
    if first && log::set_logger(logger).is_ok() {
        let most = logger.filters.iter().map(|&(_, level)| level).max();
        log::set_max_level(most.unwrap_or(LevelFilter::Info));
        hook_panics();
    }
}

/// `text` with the player's user folder written as `~`: a log is made to be sent to others, and the folder's name is
/// often theirs.
fn without_home(text: &str, home: &str) -> String {
    // A path quoted by `{:?}` has its backslashes doubled.
    text.replace(home, "~").replace(&home.replace('\\', "\\\\"), "~")
}

fn private(text: &str) -> String {
    static HOME: LazyLock<Option<String>> = LazyLock::new(|| {
        // Android's folders carry no name.
        let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let home = std::env::var(name).ok().filter(|home| home.len() > 3);
        home.filter(|_| !cfg!(target_os = "android"))
    });
    HOME.as_deref().map_or_else(|| text.to_owned(), |home| without_home(text, home))
}

/// The writer thread.
fn write(items: &Receiver<Item>) {
    for item in items {
        match item {
            Item::Line { level, stamp, text, echo } => {
                if echo {
                    echo_line(level, &stamp, &text);
                }
                let mut sink = lock(&SINK);
                let dropped = DROPPED.swap(0, Ordering::Relaxed);
                if dropped > 0 {
                    sink.raw(&format!("  ({dropped} lines dropped: the log could not keep up)"));
                }
                sink.line(&stamp, &private(&text));
            }
            Item::Flush(done) => {
                lock(&SINK).repeated();
                let _ = done.send(());
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
fn echo_line(_level: Level, stamp: &str, text: &str) {
    let _ = writeln!(std::io::stderr(), "[{stamp} {text}]");
}

#[cfg(target_os = "android")]
fn echo_line(level: Level, _stamp: &str, text: &str) {
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(
            priority: std::ffi::c_int,
            tag: *const std::ffi::c_char,
            text: *const std::ffi::c_char,
        ) -> std::ffi::c_int;
    }
    // The priorities of `android/log.h`.
    let priority = match level {
        Level::Error => 6,
        Level::Warn => 5,
        Level::Info => 4,
        Level::Debug => 3,
        Level::Trace => 2,
    };
    let text = std::ffi::CString::new(text.replace('\0', " ")).unwrap_or_default();
    // SAFETY: two NUL-terminated strings that live over the call.
    unsafe { __android_log_write(priority, c"ssd".as_ptr(), text.as_ptr()) };
}

/// Puts `text` in the file alone: for what is already printed on stderr by other means.
pub fn file_only(level: Level, text: &str) {
    if let Some(logger) = LOGGER.get() {
        logger.send(level, format!("{level:5} {text}"), false);
    }
}

/// Waits (a moment at most) until the lines logged so far are written.
pub fn flush() {
    let Some(logger) = LOGGER.get() else { return };
    let (done, written) = sync_channel(1);
    let deadline = std::time::Instant::now() + Duration::from_millis(500);
    let mut item = Item::Flush(done);
    while let Err(error) = logger.queue.try_send(item) {
        let std::sync::mpsc::TrySendError::Full(back) = error else { return };
        if std::time::Instant::now() >= deadline {
            return;
        }
        item = back;
        std::thread::sleep(Duration::from_millis(1));
    }
    let _ = written.recv_timeout(Duration::from_millis(500));
}

fn hook_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        let trace = Backtrace::force_capture();
        let text = format!("PANIC in thread {name}: {info}\n{trace}");
        if name != "log" {
            flush();
        }
        // Written here, not queued: the program may be gone before the writer's turn.
        let sink = match SINK.try_lock() {
            Ok(sink) => Some(sink),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        };
        if let Some(mut sink) = sink {
            sink.repeated();
            sink.raw(&format!("{} ERROR {}", stamp(), private(&text)));
        }
        if let Ok(mut session) = STATUS.try_lock() {
            session.panicked();
        }
        // On Android stderr comes back to the log: it is told to logcat directly instead.
        if cfg!(target_os = "android") {
            echo_line(Level::Error, "", &text);
        } else {
            previous(info);
        }
    }));
}

/// The folder of the log files.
#[must_use]
pub fn dir() -> PathBuf {
    crate::paths::data_dir().join("logs")
}

/// Where bugs are reported.
pub const ISSUES: &str = "github.com/JackRushante/DBZ-Super-Saiya-Densetsu-Rust/issues";

/// The activity's command that opens the share sheet with the logs of this session and the one before.
#[cfg(target_os = "android")]
const SHARE_LOG_COMMAND: u32 = 0x8003;

/// Gives the player the log: the system's share sheet on Android, the folder of the logs on a desktop.
pub fn show() {
    log::info!("log: the player asks for it");
    flush();
    #[cfg(target_os = "android")]
    // SAFETY: a plain SDL call; the activity's handler runs it on the UI thread.
    unsafe {
        sdl3::sys::system::SDL_SendAndroidMessage(SHARE_LOG_COMMAND, 0);
    }
    #[cfg(not(target_os = "android"))]
    {
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if let Err(error) = std::process::Command::new(program).arg(dir()).spawn() {
            log::warn!("log: the folder {} cannot be opened: {error}", dir().display());
        }
    }
}

/// The version of the game: the one of the Android package, which follows the releases.
#[must_use]
pub fn version() -> &'static str {
    include_str!("../../../android/app/build.gradle")
        .lines()
        .find_map(|line| line.trim().strip_prefix("versionName "))
        .map_or("unknown", |name| name.trim_matches(['\'', '"']))
}

/// The session's file, if [`open`] made one.
#[must_use]
pub fn current() -> Option<PathBuf> {
    lock(&SINK).file.as_ref().map(|(_, path)| path.clone())
}

/// Opens this session's file in [`dir`], once per process; the lines logged before go into it. Notes whether the
/// session before went wrong.
pub fn open() {
    if current().is_some() || std::env::var("SSD_LOG").is_ok_and(|v| v == "off") {
        return;
    }
    let dir = dir();
    if let Err(error) = std::fs::create_dir_all(&dir) {
        log::warn!("no log file: {} cannot be made: {error}", dir.display());
        return;
    }
    let trouble = went_wrong(&dir);
    UNFINISHED.store(unfinished(&dir), Ordering::Relaxed);
    let path = new_session(&dir, SystemTime::now());
    {
        let mut sink = lock(&SINK);
        let early = std::mem::take(&mut sink.early);
        if let Err(error) = sink.open(path.clone()) {
            sink.early = early;
            drop(sink);
            log::warn!("no log file: {}: {error}", path.display());
            return;
        }
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        sink.raw(&format!(
            "Dragon Ball Z: Super Saiya Densetsu Recompiled {} on {} {}, {} (times are UTC)",
            version(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            crate::chapter::date_of(seconds),
        ));
        for line in early {
            sink.raw(&line);
        }
    }
    // Not "starting": on Android the setup screens come first, and the app closed there has not failed.
    {
        let mut session = lock(&STATUS);
        session.log = Some(path);
        session.mark(Stage::Preparing);
    }
    if let Some(log) = trouble {
        log::warn!("the session before this one did not end well: see {}", log.display());
        *lock(&TROUBLE) = Some(log);
    }
}

/// Linux: the setup screens run in a process of their own, before the game's. Their lines go to `setup.log` beside the
/// sessions' files, one file written over at each launch; it says nothing of how the last session ended.
#[cfg(target_os = "linux")]
pub fn open_setup() {
    if current().is_some() || std::env::var("SSD_LOG").is_ok_and(|v| v == "off") {
        return;
    }
    let path = dir().join("setup.log");
    let opened = std::fs::create_dir_all(dir())
        .and_then(|()| std::fs::write(&path, format!("Setup of version {}\n", version())))
        .and_then(|()| lock(&SINK).open(path.clone()));
    if let Err(error) = opened {
        log::warn!("no log file: {}: {error}", path.display());
    }
}

/// The log of the last session, when it panicked or never got as far as the title screen.
fn went_wrong(dir: &Path) -> Option<PathBuf> {
    let status = std::fs::read_to_string(dir.join(SESSION)).ok()?;
    let mut lines = status.lines();
    let state = lines.next()?;
    let log = dir.join(lines.next()?);
    (matches!(state, "starting" | "panic" | "crash") && log.is_file()).then_some(log)
}

/// Whether the last session loaded the game and never reached the title screen.
fn unfinished(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(SESSION))
        .is_ok_and(|status| matches!(status.lines().next(), Some("starting" | "panic")))
}

/// [`unfinished`] of the session before this one; told once.
pub fn take_unfinished() -> bool {
    UNFINISHED.swap(false, Ordering::Relaxed)
}

/// The log of a session before this one that went wrong; told once.
pub fn take_trouble() -> Option<PathBuf> {
    lock(&TROUBLE).take()
}

/// A new file name for a session that starts at `now`, after removing all but the last `KEPT - 1` of the old ones.
fn new_session(dir: &Path, now: SystemTime) -> PathBuf {
    let mut old: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            name.starts_with("ssd-") && Path::new(name).extension().is_some_and(|ext| ext == "log")
        })
        .collect();
    // The names sort by their time of start.
    old.sort();
    for path in &old[..old.len().saturating_sub(KEPT - 1)] {
        let _ = std::fs::remove_file(path);
    }
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let day = seconds % 86_400;
    let name = format!(
        "ssd-{}-{:02}{:02}{:02}",
        crate::chapter::date_of(seconds),
        day / 3600,
        day / 60 % 60,
        day % 60
    );
    let mut path = dir.join(format!("{name}.log"));
    let mut again = 1;
    while path.exists() {
        again += 1;
        path = dir.join(format!("{name}-{again}.log"));
    }
    path
}

/// How far this session got. Only a start that never reached the game can disable data packs.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Preparing,
    Starting,
    Background,
    Running,
    Ended,
    Panic,
    Crash,
}

#[derive(Default)]
struct Session {
    log: Option<PathBuf>,
    stage: Stage,
    stopped: bool,
    /// The game of this run got on screen.
    ran: bool,
}

impl Session {
    fn mark(&mut self, stage: Stage) {
        self.stage = stage;
        match stage {
            Stage::Running => self.ran = true,
            Stage::Starting => self.ran = false,
            _ => {}
        }
        let Some(log) = &self.log else { return };
        let Some(name) = log.file_name() else { return };
        let saved =
            if self.stopped && stage == Stage::Starting { Stage::Background } else { stage };
        let state = match saved {
            Stage::Preparing => "preparing",
            Stage::Starting => "starting",
            Stage::Background => "background",
            Stage::Running => "running",
            Stage::Ended => "ended",
            Stage::Panic => "panic",
            Stage::Crash => "crash",
        };
        let text = format!("{state}\n{}\n", name.to_string_lossy());
        let _ = std::fs::write(log.with_file_name(SESSION), text);
    }

    /// A panic once the game has been on screen, even one after it ended, says nothing against what the start
    /// loaded (see [`take_unfinished`]).
    fn panicked(&mut self) {
        self.mark(if self.ran { Stage::Crash } else { Stage::Panic });
    }

    // onStop can come before the game marks its start, or just after it, while SDL is
    // still waiting for a surface. Only an unfinished start needs the exception.
    #[cfg(any(target_os = "android", test))]
    fn activity_stopped(&mut self, stopped: bool) {
        self.stopped = stopped;
        if self.stage == Stage::Starting {
            self.mark(Stage::Starting);
        }
    }
}

#[cfg(target_os = "android")]
pub fn activity_stopped(stopped: bool) {
    lock(&STATUS).activity_stopped(stopped);
}

/// Android can stop a game in the background before the journal has seen the title or enough
/// frames to mark it running. Suspend the unfinished-start check only while the game is away,
/// so the next launch keeps the data packs the background state needs.
#[cfg(target_os = "android")]
pub fn background(away: bool) {
    let mut session = lock(&STATUS);
    if matches!(session.stage, Stage::Starting | Stage::Background) {
        session.mark(if away { Stage::Background } else { Stage::Starting });
    }
}

/// Writes how far this session got: `preparing`, `starting` (the game is loading), `background` (an early suspension),
/// `running` (the game is on screen), `ended`, `panic` (before the game was on screen) or `crash` (after).
/// Nothing without a session file.
pub fn mark(state: Stage) {
    lock(&STATUS).mark(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_log_words_set_levels_by_target() {
        let plain = filters("");
        assert_eq!(level_of(&plain, "ssd_app::app"), LevelFilter::Info);
        assert_eq!(level_of(&plain, "wgpu_hal::vulkan"), LevelFilter::Warn);
        let set = filters("warn,ssd_app=debug");
        assert_eq!(level_of(&set, "ssd_app::app"), LevelFilter::Debug);
        assert_eq!(level_of(&set, "wgpu_core"), LevelFilter::Warn);
        assert_eq!(level_of(&set, "ssd_mod"), LevelFilter::Warn);
    }

    #[test]
    fn a_long_file_keeps_its_start_and_its_end_and_repeats_are_counted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ssd-a.log");
        let mut sink = Sink::new();
        sink.cap = 4096;
        sink.line("t", "before the file");
        sink.open(path.clone()).unwrap();
        for _ in 0..3 {
            sink.line("t", "again");
        }
        for n in 0..1000 {
            sink.line("t", &format!("line {n}"));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.len() <= 4096, "{}", text.len());
        assert!(
            text.starts_with("t before the file\nt again\n  (the last line came 2 more times)\n")
        );
        assert!(text.contains("left out"));
        assert!(text.ends_with("t line 999\n"));
    }

    #[test]
    fn five_sessions_are_kept_and_one_that_never_got_going_is_told() {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..7 {
            let path = new_session(dir.path(), UNIX_EPOCH + Duration::from_secs(n * 60));
            std::fs::write(path, b"x").unwrap();
        }
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names.len(), KEPT);
        assert_eq!(names[0], "ssd-1970-01-01-000200.log");
        for (state, told) in [
            ("starting", true),
            ("panic", true),
            ("crash", true),
            ("preparing", false),
            ("background", false),
            ("running", false),
            ("ended", false),
        ] {
            std::fs::write(dir.path().join(SESSION), format!("{state}\n{}\n", names[0])).unwrap();
            assert_eq!(went_wrong(dir.path()).is_some(), told, "{state}");
            let unfinished_start = matches!(state, "starting" | "panic");
            assert_eq!(unfinished(dir.path()), unfinished_start, "{state}");
        }
    }

    #[test]
    fn a_stopped_activity_suspends_only_the_unfinished_start() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("game.log");
        File::create(&log).unwrap();
        let mut session = Session { log: Some(log), ..Session::default() };
        session.activity_stopped(true);
        session.mark(Stage::Starting);
        assert!(went_wrong(dir.path()).is_none());
        assert!(!unfinished(dir.path()));
        session.activity_stopped(false);
        assert!(unfinished(dir.path()));
        session.activity_stopped(true);
        assert!(!unfinished(dir.path()));
        session.mark(Stage::Panic);
        session.activity_stopped(false);
        assert!(went_wrong(dir.path()).is_some());
        assert!(unfinished(dir.path()));
    }

    #[test]
    fn a_panic_after_the_game_was_on_screen_is_not_an_unfinished_start() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("game.log");
        File::create(&log).unwrap();
        let mut session = Session { log: Some(log), ..Session::default() };
        for stage in [Stage::Starting, Stage::Running, Stage::Ended] {
            session.mark(stage);
        }
        session.panicked();
        assert!(went_wrong(dir.path()).is_some());
        assert!(!unfinished(dir.path()));
        // The next run of the same process starts over.
        session.mark(Stage::Starting);
        session.panicked();
        assert!(unfinished(dir.path()));
    }

    #[test]
    fn the_user_folder_is_not_written() {
        let home = r"C:\Users\Someone";
        let text = format!("{home}/x and {:?}", format!("{home}/y"));
        assert_eq!(without_home(&text, home), r#"~/x and "~/y""#);
    }

    #[test]
    fn the_version_is_read_from_the_android_package() {
        assert!(version().chars().next().is_some_and(|c| c.is_ascii_digit()), "{}", version());
    }
}
