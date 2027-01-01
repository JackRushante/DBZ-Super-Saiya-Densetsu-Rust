use crate::music;
use crate::options::audio::AudioSettings;
use ssd_oracle::AudioSink;

const FREQUENCY: u64 = 48_000;
const MAX_LATENCY_MS: usize = 150;
/// The queue the rate control keeps: room for a late frame or two before the device runs dry.
const TARGET_MS: f32 = 60.0;
/// The most the playback speed is bent to get back to [`TARGET_MS`]: half a percent, which no ear hears.
const MAX_BEND: f32 = 0.005;
/// A queue a frame finds this low before its samples go in has (nearly) run dry: the frame is counted.
const DRY_MS: f32 = 2.0;
/// [`TARGET_MS`] in stereo floats.
const TARGET_FLOATS: usize = (TARGET_MS as usize * FREQUENCY as usize / 1000) * 2;
/// The sound of a game's frame in stereo floats, rounded up.
const FRAME_FLOATS: usize = 1600;
/// The fade over the sound a menu's choice leaves out ([`join`]), in stereo floats: 10 ms.
const FADE: usize = (FREQUENCY as usize / 100) * 2;
/// The most sound of hidden frames that is kept, in stereo floats: 4 s. A choice takes a few window frames.
const HIDDEN_MOST: usize = FREQUENCY as usize * 4 * 2;
/// How often the sound's health goes to the log.
const REPORT_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// What the sound did since the last report: for the log, to tell the device, the game and the queue apart.
#[derive(Debug)]
struct Health {
    since: std::time::Instant,
    /// Stereo floats the game made.
    floats: usize,
    /// Frames flushed, and those that found the queue dry.
    frames: u32,
    dry: u32,
    /// The least and the most queue a frame found, in milliseconds.
    least: f32,
    most: f32,
}

impl Health {
    fn new() -> Self {
        Self {
            since: std::time::Instant::now(),
            floats: 0,
            frames: 0,
            dry: 0,
            least: f32::MAX,
            most: 0.0,
        }
    }
}

/// Milliseconds of `bytes` of stereo f32 samples.
fn ms_of(bytes: usize) -> f32 {
    bytes as f32 / (FREQUENCY as f32 * 2.0 * 4.0) * 1000.0
}

/// The speed SDL plays the queue at for a queue of `queued_ms`: faster above the target, slower below, by up to
/// [`MAX_BEND`]. The game makes its samples on the clock of its frames, the device takes them on its own (and a
/// phone's frames are not a desktop's), so without the bend the queue drifts until it runs dry (gaps: crackle) or
/// overflows (cut samples: clicks).
pub(crate) fn rate_ratio(queued_ms: f32) -> f32 {
    1.0 + MAX_BEND * ((queued_ms - TARGET_MS) / TARGET_MS).clamp(-1.0, 1.0)
}

/// Keeps queued plus pending audio under `MAX_LATENCY_MS` by dropping the oldest pending samples.
///
/// Frame pacing is driven by the clock, so the SDL queue can drift away from the emulator's
/// sample production; this is the drift rule. Whole stereo frames are dropped, never a single
/// channel.
pub(crate) fn trim_for_latency(queued_bytes: usize, frequency: u64, pending: &mut Vec<f32>) {
    let max_bytes = (frequency as usize * MAX_LATENCY_MS / 1000) * 2 * 4;
    let total = queued_bytes + pending.len() * 4;
    if total > max_bytes {
        let excess_floats = ((total - max_bytes) / 4).min(pending.len());
        let excess_floats = excess_floats - excess_floats % 2;
        pending.drain(..excess_floats);
    }
}

/// A window frame of a menu's choice, whose frames run in one go behind the curtain: they make their sound many times
/// faster than the device takes it. `pending` is that sound, `hidden` the one before it that was not played. Leaves in
/// `pending` the next `now` floats, so that the music goes on from where it was, and keeps the others.
fn play_on(hidden: &mut Vec<f32>, pending: &mut Vec<f32>, now: usize) {
    hidden.append(pending);
    hidden.truncate(HIDDEN_MOST);
    pending.extend(hidden.drain(..now.min(hidden.len())));
}

/// The first window frame after a choice: what is left of `hidden` is never played, and the music goes from there to
/// where the game is now, in one place and with a fade. Of `pending` only the newest `room` floats are kept: the queue
/// gets back to its level here, where a cut is made anyway.
fn join(hidden: &mut Vec<f32>, pending: &mut Vec<f32>, room: usize) {
    if !hidden.is_empty() {
        pending.drain(..pending.len().saturating_sub(room));
        let fade = FADE.min(hidden.len()).min(pending.len());
        for (at, (new, old)) in pending.iter_mut().zip(&hidden[..fade]).enumerate() {
            // (the two channels of a sample have the same weight)
            let weight = (at / 2) as f32 / (fade / 2) as f32;
            *new = old * (1.0 - weight) + *new * weight;
        }
    }
    hidden.clear();
}

/// Audio output: collects the samples of a frame and queues them to an SDL3 playback stream.
pub struct Audio {
    stream: Option<sdl3::audio::AudioStreamOwner>,
    paused: bool,
    pending: Vec<f32>,
    /// The sound of a menu's hidden frames that was not played (see [`play_on`]).
    hidden: Vec<f32>,
    /// The length of `pending` where this window frame's hidden frames start, if it has any.
    heard: Option<usize>,
    settings: AudioSettings,
    /// The tracks of a music pack, added to the game's samples.
    music: Option<music::Player>,
    /// The queue at the last frame's end, in milliseconds.
    queued_ms: f32,
    /// The frames that found the queue dry (under [`DRY_MS`]): each may be a gap the ear hears.
    underruns: u32,
    health: Health,
}

pub(crate) fn open_with<F>(open: F) -> Audio
where
    F: FnOnce() -> Result<sdl3::audio::AudioStreamOwner, String>,
{
    let stream = open().inspect_err(|e| log::warn!("audio unavailable, running muted: {e}")).ok();
    Audio {
        pending: if stream.is_some() { Vec::with_capacity(4096) } else { Vec::new() },
        stream,
        paused: false,
        hidden: Vec::new(),
        heard: None,
        settings: AudioSettings::default(),
        music: None,
        queued_ms: 0.0,
        underruns: 0,
        health: Health::new(),
    }
}

impl Audio {
    /// Opens the default playback device; never fails, falling back to muted output.
    pub fn open(sdl: &sdl3::Sdl) -> Audio {
        open_with(|| Self::stream(sdl))
    }

    /// With blocking on pause disabled, SDL leaves the device running. Release it until the game returns.
    #[cfg(target_os = "android")]
    pub fn suspend(&mut self) {
        self.stream = None;
    }

    /// A playback device appeared or the game resumed: a muted output opens it. SDL moves an active
    /// stream to the system's default device by itself.
    pub fn reopen(&mut self, sdl: &sdl3::Sdl) {
        self.reopen_with(|| Self::stream(sdl));
    }

    fn reopen_with<F>(&mut self, open: F)
    where
        F: FnOnce() -> Result<sdl3::audio::AudioStreamOwner, String>,
    {
        if self.stream.is_none() {
            // The volume and the tracks stay as they were.
            let mut output = open_with(open);
            output.set_paused(self.paused);
            self.stream = output.stream;
        }
    }

    /// Keep the queued samples while the game is paused. An empty queue can leave a gap
    /// when the playback device asks for more than the first frame supplies.
    pub fn set_paused(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        if let Some(stream) = &self.stream {
            let result = if paused { stream.pause() } else { stream.resume() };
            if let Err(e) = result {
                log::warn!("cannot change the audio pause state: {e}");
            }
        }
    }

    fn stream(sdl: &sdl3::Sdl) -> Result<sdl3::audio::AudioStreamOwner, String> {
        let audio = sdl.audio().map_err(|e| e.to_string())?;
        let spec = sdl3::audio::AudioSpec {
            freq: Some(FREQUENCY as i32),
            channels: Some(2),
            format: Some(sdl3::audio::AudioFormat::f32_sys()),
        };
        // The stream opens its own device. Opening one here too keeps the hardware active after suspend.
        let device = audio.default_playback_device();
        let stream = device.open_device_stream(Some(&spec)).map_err(|e| e.to_string())?;
        // What the device really is: its rate and how many sample frames it takes at a time.
        let mut real = sdl3::sys::audio::SDL_AudioSpec::default();
        let mut frames = 0;
        // SAFETY: the stream is alive; SDL fills the two out values.
        let known = unsafe {
            let id = sdl3::sys::audio::SDL_GetAudioStreamDevice(stream.raw());
            sdl3::sys::audio::SDL_GetAudioDeviceFormat(id, &raw mut real, &raw mut frames)
        };
        if known {
            log::info!(
                "sound device: {} Hz, {} channels, {frames} sample frames at a time ({:.1} ms)",
                real.freq,
                real.channels,
                frames as f32 * 1000.0 / real.freq.max(1) as f32
            );
        }
        // Silence first, so the first frames do not find the device dry.
        stream.put_data_f32(&Self::silence()).map_err(|e| e.to_string())?;
        stream.resume().map_err(|e| e.to_string())?; // device streams start paused
        Ok(stream)
    }

    /// The target's worth of silence.
    fn silence() -> Vec<f32> {
        vec![0.0; (FREQUENCY as f32 * TARGET_MS / 1000.0) as usize * 2]
    }

    /// Discard the sound from before a state load. Drawing the first new frame can take longer
    /// than the whole queue, so hold the silence until that frame has supplied its samples.
    pub fn silence_queued(&mut self) {
        self.set_paused(true);
        self.hidden.clear();
        let Some(stream) = &self.stream else { return };
        if let Err(e) = stream.clear().and_then(|()| stream.put_data_f32(&Self::silence())) {
            log::warn!("cannot drop the queued audio: {e}");
        }
    }

    /// A muted output, with no device: what a run without sound has (the bench).
    pub fn muted() -> Audio {
        open_with(|| Err("muted".to_owned()))
    }

    /// The queue at the last frame's end in milliseconds, and the frames so far that found it empty.
    pub fn health(&self) -> (f32, u32) {
        (self.queued_ms, self.underruns)
    }

    /// Sets the volume and the output the samples are shaped by from now on.
    pub fn set_settings(&mut self, settings: AudioSettings) {
        self.settings = settings;
    }

    /// Plays the tracks of `library` when [`Audio::set_theme`] asks for one.
    pub fn set_music(&mut self, library: std::sync::Arc<music::Library>) {
        self.music = (library.mask() != 0).then(|| music::Player::new(library));
    }

    /// The theme whose track plays from now on (`None`: the game's own music).
    pub fn set_theme(&mut self, theme: Option<u8>) {
        if let Some(music) = self.music.as_mut() {
            music.set_theme(theme);
        }
    }

    pub fn frequency() -> u64 {
        FREQUENCY
    }

    pub fn is_muted(&self) -> bool {
        self.stream.is_none()
    }

    /// The frames from here to the end of the window frame are those of a menu's choice behind its curtain, which take
    /// no time: their sound is not played at once.
    pub fn hide_the_rest(&mut self) {
        self.heard = Some(self.pending.len());
    }

    /// Takes out of the sound of this window frame, for a queue of `queued` bytes, what the device is to play.
    fn take_heard(&mut self, queued: usize) {
        // (whole samples: two channels)
        let lack = TARGET_FLOATS.saturating_sub(queued / 4) & !1;
        match self.heard.take() {
            // A long choice empties the queue: its own sound fills it again
            Some(heard) => play_on(&mut self.hidden, &mut self.pending, heard.max(lack)),
            None => join(&mut self.hidden, &mut self.pending, lack.max(FRAME_FLOATS)),
        }
    }

    /// Flushes the samples pushed during the frame to SDL, trimming them to the latency cap.
    pub fn end_frame(&mut self) {
        let Some(stream) = &self.stream else {
            self.pending.clear();
            self.hidden.clear();
            self.heard = None;
            return;
        };
        let queued = stream.queued_bytes().map_or(0, |q| q.max(0) as usize);
        let found = ms_of(queued);
        let health = &mut self.health;
        health.floats += self.pending.len();
        health.frames += 1;
        health.least = health.least.min(found);
        health.most = health.most.max(found);
        if found < DRY_MS && !self.pending.is_empty() {
            self.underruns += 1;
            health.dry += 1;
        }
        let elapsed = health.since.elapsed();
        if elapsed >= REPORT_EVERY {
            log::info!(
                "sound: the game made {:.0} samples/s over {} flushes, {} dry; the queue a flush found {:.1} to {:.1} ms",
                health.floats as f64 / 2.0 / elapsed.as_secs_f64(),
                health.frames,
                health.dry,
                health.least,
                health.most
            );
            *health = Health::new();
        }
        self.take_heard(queued);
        let Some(stream) = &self.stream else { return };
        trim_for_latency(queued, FREQUENCY, &mut self.pending);
        // After the trim, so that a fast-forward does not rush the track.
        if let Some(music) = self.music.as_mut() {
            let settings = self.settings;
            music.mix(&mut self.pending, |left, right| settings.shape(left, right));
        }
        if let Err(e) = stream.put_data_f32(&self.pending) {
            log::warn!("dropping audio after SDL error: {e}");
        }
        self.queued_ms = ms_of(queued + self.pending.len() * 4);
        // SAFETY: the stream is alive (owned by `self`); the call only sets the stream's playback ratio.
        unsafe {
            sdl3::sys::audio::SDL_SetAudioStreamFrequencyRatio(
                stream.raw(),
                rate_ratio(self.queued_ms),
            );
        }
        self.pending.clear();
    }
}

impl AudioSink for Audio {
    fn push(&mut self, left: f32, right: f32) {
        if !self.is_muted() {
            let (left, right) = self.settings.shape(left, right);
            self.pending.push(left);
            self.pending.push(right);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sound as the game opens it, on SDL's dummy driver, which takes the samples at the device's rate and plays
    /// nothing (no real card is touched): a second of samples is consumed, closing the stream closes the device, and
    /// it opens again.
    #[test]
    #[ignore = "starts SDL, which only one thread of a process may do: run it alone"]
    fn the_sound_plays_and_closing_it_lets_the_device_go() {
        use std::thread::sleep;
        use std::time::Duration;
        assert!(sdl3::hint::set("SDL_AUDIO_DRIVER", "dummy"));
        let sdl = sdl3::init().unwrap();
        let subsystem = sdl.audio().unwrap();
        assert_eq!(subsystem.current_audio_driver(), "dummy");
        // What the default device is set to now: its own default while it is closed.
        let format = || {
            let mut spec = sdl3::sys::audio::SDL_AudioSpec::default();
            let mut frames = 0;
            // SAFETY: SDL fills the two out values.
            assert!(unsafe {
                sdl3::sys::audio::SDL_GetAudioDeviceFormat(
                    sdl3::sys::audio::SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK,
                    &raw mut spec,
                    &raw mut frames,
                )
            });
            (spec.format.0, spec.channels, spec.freq)
        };
        let closed = format();
        let mut audio = Audio::open(&sdl);
        for turn in ["opened", "opened again"] {
            let stream = audio.stream.as_ref().expect("a stream");
            let open = format();
            stream.put_data_f32(&vec![0.0; FREQUENCY as usize * 2]).unwrap();
            let queued = || ms_of(usize::try_from(stream.queued_bytes().unwrap()).unwrap());
            let start = queued();
            sleep(Duration::from_millis(500));
            let half = queued();
            sleep(Duration::from_millis(1000));
            let end = queued();
            println!(
                "{turn}: {open:?} (closed {closed:?}); queued {start:.0} ms, after 0.5 s {half:.0}, after 1.5 s {end:.0}"
            );
            assert!(start > 900.0 && (250.0..800.0).contains(&half), "taken at the device's rate");
            assert!(end < 1.0, "all of it was taken");
            audio.set_paused(true);
            assert!(audio.stream.as_ref().unwrap().device_paused().unwrap());
            // A state loaded during the pause: its own silence is all that is queued, and the pause stays.
            let stream = audio.stream.as_ref().unwrap();
            stream.put_data_f32(&vec![0.5; FREQUENCY as usize * 2]).unwrap();
            audio.silence_queued();
            let stream = audio.stream.as_ref().unwrap();
            let queued = ms_of(usize::try_from(stream.queued_bytes().unwrap()).unwrap());
            assert!((queued - TARGET_MS).abs() < 1.0, "{queued} ms queued");
            assert!(stream.device_paused().unwrap());
            // A load while playing must also hold the silence until the new frame is ready.
            audio.set_paused(false);
            audio.silence_queued();
            assert!(audio.stream.as_ref().unwrap().device_paused().unwrap());
            audio.stream = None;
            assert_eq!(format(), closed, "no stream, no open device");
            audio.reopen(&sdl);
            assert!(audio.stream.as_ref().unwrap().device_paused().unwrap());
            audio.set_paused(false);
        }
    }

    #[test]
    fn open_failure_falls_back_to_muted() {
        let mut audio = open_with(|| Err("no device".to_owned()));
        assert!(audio.is_muted());
        assert_eq!(Audio::frequency(), 48_000);
        audio.push(0.5, -0.5);
        assert!(audio.pending.is_empty(), "a muted Audio must not accumulate samples");
        audio.end_frame(); // must not panic
    }

    /// The sound of `frames` game frames from sample `from` on: each sample is its own number, on both channels.
    fn counted(from: usize, frames: usize) -> Vec<f32> {
        (from..from + frames * 800).flat_map(|n| [n as f32, n as f32]).collect()
    }

    #[test]
    fn the_music_goes_on_over_a_menus_hidden_frames_and_jumps_once() {
        let mut hidden = Vec::new();
        let mut played = Vec::new();
        // Three window frames of a choice, of 10 frames each: one frame's sound is played in each, one after the other.
        for turn in 0..3 {
            let mut pending = counted(turn * 8000, 10);
            play_on(&mut hidden, &mut pending, FRAME_FLOATS);
            played.extend(pending);
        }
        assert_eq!(played, counted(0, 3), "no sample is skipped while the choice runs");
        assert_eq!(hidden, counted(2400, 27));
        // The choice is over: the next frame starts at the next sample and ends where the game is.
        let mut pending = counted(24_000, 1);
        join(&mut hidden, &mut pending, FRAME_FLOATS);
        assert_eq!(pending.len(), FRAME_FLOATS);
        assert_eq!(pending[..2], [2400.0, 2400.0], "it goes on from the last sample played");
        assert_eq!(pending[FADE..], counted(24_000, 1)[FADE..], "and is the game's after the fade");
        assert!(
            pending.chunks(2).all(|pair| pair[0].to_bits() == pair[1].to_bits()),
            "the channels stay together"
        );
        let steepest = pending.windows(3).map(|w| (w[2] - w[0]).abs()).fold(0.0, f32::max);
        assert!(steepest < 21_600.0 / 400.0, "no step in the sound: {steepest}");
        assert_eq!(hidden, Vec::<f32>::new());
        // From then on the sound is as the game makes it.
        let mut pending = counted(24_800, 4);
        join(&mut hidden, &mut pending, FRAME_FLOATS);
        assert_eq!(pending, counted(24_800, 4));
    }

    #[test]
    fn a_long_choice_fills_the_queue_it_emptied_and_the_jump_levels_it() {
        let mut audio = Audio::muted();
        audio.pending = counted(0, 1);
        audio.hide_the_rest();
        audio.pending.extend(counted(800, 40));
        audio.take_heard(0);
        assert_eq!(audio.pending.len(), TARGET_FLOATS, "the whole target from an empty queue");
        assert_eq!(audio.pending[..], counted(0, 41)[..TARGET_FLOATS]);
        // The window frame after it runs the frames the clock owes: the queue keeps its level all the same.
        audio.pending = counted(32_800, 4);
        audio.take_heard(TARGET_FLOATS * 4);
        assert_eq!(audio.pending.len(), FRAME_FLOATS);
        assert_eq!(audio.pending[FADE..], counted(35_200, 1)[FADE..], "the newest sound");
        // A choice that never ends keeps a few seconds at most.
        audio.hide_the_rest();
        audio.pending.resize(HIDDEN_MOST * 2, 0.0);
        audio.take_heard(TARGET_FLOATS * 4);
        assert!(audio.hidden.len() <= HIDDEN_MOST);
    }

    #[test]
    fn the_rate_bends_toward_the_target_queue_by_half_a_percent_at_most() {
        assert!((rate_ratio(TARGET_MS) - 1.0).abs() < 1e-6);
        assert!(rate_ratio(90.0) > 1.0, "a full queue plays a little faster");
        assert!(rate_ratio(30.0) < 1.0, "a low one a little slower");
        assert!((rate_ratio(10_000.0) - 1.005).abs() < 1e-6);
        assert!((rate_ratio(0.0) - 0.995).abs() < 1e-6);
    }

    #[test]
    fn bytes_of_stereo_floats_are_counted_in_milliseconds() {
        assert!((ms_of(48_000 * 2 * 4) - 1000.0).abs() < 1e-3);
        assert!((ms_of(800 * 2 * 4) - 16.667).abs() < 1e-2, "a game frame's 800 samples");
    }

    #[test]
    fn latency_trim_drops_oldest_samples_above_150ms() {
        let freq = 48_000;
        let max_bytes = (freq as usize * 150 / 1000) * 2 * 4; // 57_600
        // pending = 0.0, 1.0, ... 1599.0 (6400 bytes)
        let fresh = || (0..1600).map(|i| i as f32).collect::<Vec<f32>>();

        // total = queued + 6400 = max + 12 bytes -> 3 excess floats, aligned down to 2 (one stereo frame)
        let mut pending = fresh();
        trim_for_latency(max_bytes - 6400 + 12, freq, &mut pending);
        assert_eq!(pending.len(), 1598);
        assert_eq!(pending[0], 2.0, "oldest samples are dropped first");
        assert_eq!(*pending.last().unwrap(), 1599.0, "newest samples are kept");

        // exactly at the cap: untouched
        let mut at_cap = fresh();
        trim_for_latency(max_bytes - 6400, freq, &mut at_cap);
        assert_eq!(at_cap.len(), 1600);

        // far above the cap: everything pending may go, but never more than pending
        let mut all = fresh();
        trim_for_latency(max_bytes + 100_000, freq, &mut all);
        assert_eq!(all, Vec::<f32>::new());
    }
}
