//! The recorded tracks of a music pack (`docs/mods/music.md`). The game says which theme's track it wants
//! ([`ssd_game::mods::music::playing`]); this decodes the Ogg Vorbis file as it goes, loops it, fades at changes and
//! adds it to the samples handed to the speakers. Nothing here reaches the machine but the one write that says which
//! themes have a track ([`mask`]).

use crate::vorbis_check;
use lewton::inside_ogg::OggStreamReader;
use std::fs::File;
use std::io::BufReader;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// The rate of the output (the app's audio device).
const RATE: u32 = 48_000;
/// The length of the fades, in output frames.
const FADE_IN: u32 = RATE / 5;
const FADE_OUT: u32 = RATE / 3;
/// How far ahead of the position a track is decoded, in frames: more than two Vorbis blocks, so that the file's end is
/// known before the playing gets to it.
const AHEAD: usize = 16_384;

/// The track of one theme.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub path: PathBuf,
    /// Where the loop goes back to, and where it ends (`None`: the end of the file), in milliseconds.
    pub loop_start: u32,
    pub loop_end: Option<u32>,
    /// 1.0: as recorded.
    pub volume: f32,
    /// The sound of fewer bits and a lower rate the pack asks for.
    pub bits: Option<u8>,
    pub rate: Option<u32>,
}

/// The tracks of a run, by theme code (`code - 1`).
#[derive(Debug, Default)]
pub struct Library {
    tracks: [Option<Track>; ssd_mod::music::THEMES.len()],
}

impl Library {
    /// The tracks of the music packs of `packs`, each with the folder its files are read from. A file that does not open
    /// as Ogg Vorbis is left out with a warning: its theme keeps the game's music.
    pub fn new<'a>(packs: impl IntoIterator<Item = (&'a Path, &'a ssd_mod::Manifest)>) -> Self {
        let mut library = Self::default();
        for (folder, manifest) in packs {
            let settings = manifest.music.unwrap_or_default();
            for entry in &manifest.track {
                let Some(code) = ssd_mod::music::code(&entry.theme) else { continue };
                let path = folder.join(&entry.file);
                if let Err(error) = open(&path) {
                    log::warn!("the track {} is not played: {error}", path.display());
                    continue;
                }
                library.tracks[usize::from(code - 1)] = Some(Track {
                    path,
                    loop_start: entry.loop_start.map_or(0, |time| time.0),
                    loop_end: entry.loop_end.map(|time| time.0),
                    volume: f32::from(entry.volume.unwrap_or(100)) / 100.0,
                    bits: settings.bits,
                    rate: settings.rate,
                });
            }
        }
        library
    }

    /// The themes with a track: bit `code - 1` for each.
    #[must_use]
    pub fn mask(&self) -> u16 {
        self.tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| track.is_some())
            .fold(0, |mask, (i, _)| mask | 1 << i)
    }

    fn track(&self, code: u8) -> Option<&Track> {
        self.tracks.get(usize::from(code.checked_sub(1)?))?.as_ref()
    }
}

/// The library of this run (Android runs the game more than once in a process: each run sets its own).
static RUN: Mutex<Option<Arc<Library>>> = Mutex::new(None);

pub fn configure(library: Library) {
    *RUN.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(library));
}

#[must_use]
pub fn library() -> Arc<Library> {
    RUN.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default()
}

/// The themes of this run's library with a track (see [`Library::mask`]).
#[must_use]
pub fn mask() -> u16 {
    library().mask()
}

type Reader = OggStreamReader<BufReader<File>>;

fn open(path: &Path) -> Result<Reader, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    vorbis_check::headers(BufReader::new(file))?;
    let file = File::open(path).map_err(|e| e.to_string())?;
    // A header damaged in other ways can make the decoder panic: the track is left out, the game goes on.
    let reader = catch_unwind(|| OggStreamReader::new(BufReader::new(file)))
        .map_err(|_| "its headers cannot be decoded".to_owned())?
        .map_err(|e| e.to_string())?;
    if reader.ident_hdr.audio_sample_rate == 0 || reader.ident_hdr.audio_channels == 0 {
        return Err("no sound in it".to_owned());
    }
    Ok(reader)
}

/// One track playing: what is decoded of it so far (stereo, at its own rate), and where it is.
struct Voice {
    theme: u8,
    reader: Option<Reader>,
    channels: usize,
    decoded: Vec<[i16; 2]>,
    /// The position in `decoded`, in frames, and how far an output frame moves it.
    at: f64,
    step: f64,
    loop_start: usize,
    loop_end: Option<usize>,
    volume: f32,
    /// 0.0 to 1.0, and its change per output frame (negative: fading out).
    fade: f32,
    fade_step: f32,
    /// The crush: the frames of the output one sample is held for, the levels of a sample, and the sample held.
    hold: f64,
    held_for: f64,
    levels: Option<f32>,
    held: (f32, f32),
}

impl Voice {
    fn start(theme: u8, track: &Track) -> Option<Self> {
        let reader = open(&track.path)
            .inspect_err(|e| log::warn!("the track {} is not played: {e}", track.path.display()))
            .ok()?;
        let rate = reader.ident_hdr.audio_sample_rate;
        let frames = |millis: u32| (u64::from(millis) * u64::from(rate) / 1000) as usize;
        Some(Self {
            theme,
            channels: usize::from(reader.ident_hdr.audio_channels),
            reader: Some(reader),
            decoded: Vec::new(),
            at: 0.0,
            step: f64::from(rate) / f64::from(RATE),
            loop_start: frames(track.loop_start),
            loop_end: track.loop_end.map(frames),
            volume: track.volume,
            fade: 0.0,
            fade_step: 1.0 / FADE_IN as f32,
            hold: track.rate.map_or(1.0, |rate| (f64::from(RATE) / f64::from(rate)).max(1.0)),
            held_for: 0.0,
            levels: track.bits.map(|bits| f32::from(1_u16 << (bits.clamp(4, 16) - 1))),
            held: (0.0, 0.0),
        })
    }

    /// Decodes until `frames` frames are there, or the file ends.
    fn decode_to(&mut self, frames: usize) {
        while self.decoded.len() < frames {
            let Some(reader) = self.reader.as_mut() else { return };
            let decoded = catch_unwind(AssertUnwindSafe(|| reader.read_dec_packet_itl()));
            let Ok(packet) = decoded else {
                log::warn!("a track stops decoding: its data cannot be read");
                self.reader = None;
                return;
            };
            match packet {
                Ok(Some(samples)) => {
                    let channels = self.channels;
                    self.decoded.extend(
                        samples
                            .chunks_exact(channels)
                            .map(|c| [c[0], c[usize::from(channels > 1)]]),
                    );
                }
                // The end: the last block runs past it, and the stream's last granule position says where it is.
                Ok(None) => {
                    if let Some(end) = reader.get_last_absgp() {
                        self.decoded.truncate(end as usize);
                    }
                    self.reader = None;
                }
                Err(error) => {
                    log::warn!("a track stops decoding: {error}");
                    self.reader = None;
                }
            }
        }
    }

    /// The track's sample at the position, looped, and the position moved by one output frame.
    fn sample(&mut self) -> (f32, f32) {
        let mut index = self.at as usize;
        self.decode_to(index + AHEAD);
        let ended = self.reader.is_none().then_some(self.decoded.len());
        let end = match (self.loop_end, ended) {
            (Some(end), Some(len)) => Some(end.min(len)),
            (end, len) => end.or(len),
        };
        if let Some(end) = end
            && index >= end
        {
            let start = self.loop_start.min(end.saturating_sub(1));
            let length = (end - start).max(1);
            self.at = start as f64 + (self.at - end as f64).rem_euclid(length as f64);
            index = self.at as usize;
        }
        let at = |i: usize| self.decoded.get(i).copied().unwrap_or([0, 0]);
        let next = match end {
            Some(end) if index + 1 >= end => self.loop_start.min(end.saturating_sub(1)),
            _ => index + 1,
        };
        let (a, b, t) = (at(index), at(next), (self.at - index as f64) as f32);
        let mix = |k: usize| (f32::from(a[k]) + (f32::from(b[k]) - f32::from(a[k])) * t) / 32_768.0;
        let sample = (mix(0), mix(1));
        self.at += self.step;
        sample
    }

    /// The next output frame; `None` once the voice has faded out.
    fn next(&mut self) -> Option<(f32, f32)> {
        self.fade = (self.fade + self.fade_step).min(1.0);
        if self.fade <= 0.0 {
            return None;
        }
        let sample = self.sample();
        // The crush: one sample held for `hold` output frames, on a grid of `levels` steps a side.
        self.held_for -= 1.0;
        if self.held_for <= 0.0 {
            self.held_for += self.hold;
            self.held = match self.levels {
                Some(levels) => {
                    ((sample.0 * levels).round() / levels, (sample.1 * levels).round() / levels)
                }
                None => sample,
            };
        }
        let gain = self.fade * self.volume;
        Some((self.held.0 * gain, self.held.1 * gain))
    }
}

/// What plays: the track of the theme the game asks for, and the ones fading out.
pub struct Player {
    library: Arc<Library>,
    theme: Option<u8>,
    voices: Vec<Voice>,
}

impl Player {
    #[must_use]
    pub fn new(library: Arc<Library>) -> Self {
        Self { library, theme: None, voices: Vec::new() }
    }

    /// The theme whose track is to play from now on (`None`: the game's own music).
    pub fn set_theme(&mut self, theme: Option<u8>) {
        if theme == self.theme {
            return;
        }
        self.theme = theme;
        for voice in &mut self.voices {
            voice.fade_step = -1.0 / FADE_OUT as f32;
        }
        let Some(code) = theme else { return };
        // A theme that comes back while it still fades out goes on from where it is.
        if let Some(voice) = self.voices.iter_mut().find(|voice| voice.theme == code) {
            voice.fade_step = 1.0 / FADE_IN as f32;
        } else if let Some(voice) =
            self.library.track(code).and_then(|track| Voice::start(code, track))
        {
            self.voices.push(voice);
        }
    }

    /// Adds the next frames of the tracks to `out`, interleaved stereo at 48 kHz, each frame shaped by `shape`.
    pub fn mix(&mut self, out: &mut [f32], shape: impl Fn(f32, f32) -> (f32, f32)) {
        if self.voices.is_empty() {
            return;
        }
        for frame in out.as_chunks_mut::<2>().0 {
            let (mut left, mut right) = (0.0, 0.0);
            self.voices.retain_mut(|voice| {
                let Some((l, r)) = voice.next() else { return false };
                left += l;
                right += r;
                true
            });
            let (left, right) = shape(left, right);
            frame[0] = (frame[0] + left).clamp(-1.0, 1.0);
            frame[1] = (frame[1] + right).clamp(-1.0, 1.0);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fmt::Write as _;
    use std::num::{NonZeroU8, NonZeroU32};

    /// An Ogg Vorbis file of `parts`, each a tone of `hz` for `millis` milliseconds, mono at `rate`, made here.
    pub fn tone(rate: u32, parts: &[(f32, u32)]) -> Vec<u8> {
        let mut samples = Vec::new();
        for &(hz, millis) in parts {
            for i in 0..u64::from(rate) * u64::from(millis) / 1000 {
                let phase = std::f32::consts::TAU * hz * i as f32 / rate as f32;
                samples.push(0.5 * phase.sin());
            }
        }
        let mut out = Vec::new();
        let mut encoder = vorbis_rs::VorbisEncoderBuilder::new(
            NonZeroU32::new(rate).unwrap(),
            NonZeroU8::new(1).unwrap(),
            &mut out,
        )
        .unwrap()
        .build()
        .unwrap();
        for block in samples.chunks(4096) {
            encoder.encode_audio_block([block]).unwrap();
        }
        encoder.finish().unwrap();
        out
    }

    /// A music pack's manifest with a track per `(theme, file, more lines)`, written with its files into `dir`.
    fn library(dir: &Path, tracks: &[(&str, &str, &str, Vec<u8>)], more: &str) -> Library {
        let mut text =
            "[pack]\nid = \"music.test\"\nname = \"t\"\nversion = \"1.0.0\"\ngame = \"0\"\n"
                .to_owned()
                + more;
        for (theme, file, keys, bytes) in tracks {
            writeln!(
                text,
                "[[track]]
theme = \"{theme}\"
file = \"{file}\"
{keys}"
            )
            .unwrap();
            std::fs::write(dir.join(file), bytes).unwrap();
        }
        std::fs::write(dir.join("pack.toml"), text).unwrap();
        let pack = ssd_mod::Pack::from_dir(dir).unwrap();
        Library::new([(dir, &pack.manifest)])
    }

    /// `millis` of output from the player, left channel.
    fn play(player: &mut Player, millis: u32) -> Vec<f32> {
        let mut out = vec![0.0; (RATE * millis / 1000) as usize * 2];
        player.mix(&mut out, |l, r| (l, r));
        out.iter().step_by(2).copied().collect()
    }

    /// The frequency of `samples` by its rises through zero.
    fn hz(samples: &[f32]) -> f32 {
        let rises = samples.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        rises as f32 * RATE as f32 / samples.len() as f32
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |peak, s| peak.max(s.abs()))
    }

    #[test]
    fn a_track_plays_at_its_own_pitch_with_the_fades_and_stops() {
        let dir = tempfile::tempdir().unwrap();
        let library =
            library(dir.path(), &[("boss", "b.ogg", "", tone(22_050, &[(500.0, 2000)]))], "");
        assert_eq!(library.mask(), 1 << 4);
        let mut player = Player::new(Arc::new(library));
        assert!(play(&mut player, 100).iter().all(|&s| s.abs() < 1e-9), "no theme, no sound");
        player.set_theme(Some(5));
        let start = play(&mut player, 20);
        assert!(peak(&start) < 0.1, "it fades in: {}", peak(&start));
        play(&mut player, 300);
        let full = play(&mut player, 500);
        assert!((peak(&full) - 0.5).abs() < 0.1, "{}", peak(&full));
        assert!((hz(&full) - 500.0).abs() < 10.0, "{}", hz(&full));
        player.set_theme(None);
        play(&mut player, 400);
        assert!(play(&mut player, 100).iter().all(|&s| s.abs() < 1e-9), "faded out and gone");
    }

    #[test]
    fn a_track_loops_back_to_its_loop_start_from_its_loop_end() {
        let dir = tempfile::tempdir().unwrap();
        // 500 ms at 300 Hz, then 500 ms at 900 Hz, then 500 ms at 2000 Hz past the loop's end.
        let bytes = tone(48_000, &[(300.0, 500), (900.0, 500), (2000.0, 500)]);
        let keys = "loop_start = 0.5\nloop_end = 1.0";
        let mut player =
            Player::new(Arc::new(library(dir.path(), &[("field", "f.ogg", keys, bytes)], "")));
        player.set_theme(Some(3));
        let out = play(&mut player, 3000);
        let at = |millis: usize| hz(&out[millis * 48..(millis + 200) * 48]);
        assert!((at(250) - 300.0).abs() < 20.0, "the intro once: {}", at(250));
        for millis in [700, 1200, 1700, 2700] {
            assert!((at(millis) - 900.0).abs() < 20.0, "{millis}: {}", at(millis));
        }
    }

    #[test]
    fn a_track_without_loop_points_starts_again_and_volume_and_crush_apply() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = tone(48_000, &[(400.0, 300)]);
        let library = library(
            dir.path(),
            &[("sad", "s.ogg", "volume = 50", bytes)],
            "[music]\nbits = 4\nrate = 8000\n",
        );
        let mut player = Player::new(Arc::new(library));
        player.set_theme(Some(7));
        play(&mut player, 500);
        let out = play(&mut player, 1000);
        assert!(peak(&out[40_000..]) > 0.15, "still playing past the file's end");
        assert!(peak(&out) < 0.35, "half volume");
        let changes = out.windows(2).filter(|w| (w[0] - w[1]).abs() > 1e-9).count();
        assert!(changes <= 8000, "held at 8000 samples a second: {changes}");
        assert!(out.iter().all(|s| (s * 16.0 - (s * 16.0).round()).abs() < 1e-4), "4 bits");
    }

    #[test]
    fn a_track_ends_where_the_file_says_not_at_the_end_of_its_last_block() {
        let dir = tempfile::tempdir().unwrap();
        for millis in [300_u32, 1000] {
            let path = dir.path().join(format!("{millis}.ogg"));
            std::fs::write(&path, tone(48_000, &[(400.0, millis)])).unwrap();
            let track =
                Track { path, loop_start: 0, loop_end: None, volume: 1.0, bits: None, rate: None };
            let mut voice = Voice::start(3, &track).unwrap();
            voice.decode_to(usize::MAX);
            assert_eq!(voice.decoded.len(), millis as usize * 48, "{millis} ms");
        }
    }

    #[test]
    fn a_file_that_does_not_decode_leaves_its_theme_to_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let tracks = [("boss", "b.ogg", "", b"OggS but nothing else".to_vec())];
        assert_eq!(library(dir.path(), &tracks, "").mask(), 0);
    }

    #[test]
    fn the_tracks_are_shaped_and_added_to_what_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let library =
            library(dir.path(), &[("story", "s.ogg", "", tone(48_000, &[(500.0, 1000)]))], "");
        let mut player = Player::new(Arc::new(library));
        player.set_theme(Some(2));
        let mut out = vec![0.25; 48_000];
        player.mix(&mut out, |_, _| (0.0, 0.0));
        assert!(
            out.iter().all(|&s| (s - 0.25).abs() < 1e-9),
            "at volume zero the game's samples are as they were"
        );
    }

    /// The checksum of an Ogg page (its own four bytes at zero).
    fn page_crc(page: &[u8]) -> u32 {
        page.iter().fold(0_u32, |mut crc, &byte| {
            crc ^= u32::from(byte) << 24;
            for _ in 0..8 {
                crc = (crc << 1) ^ if crc & 0x8000_0000 != 0 { 0x04C1_1DB7 } else { 0 };
            }
            crc
        })
    }

    /// `ogg` with `bytes` written `after` bytes past the first `find`, its page's checksum made right again.
    fn patched(ogg: &[u8], find: &[u8], after: usize, bytes: &[u8]) -> Vec<u8> {
        let mut out = ogg.to_vec();
        let at = out.windows(find.len()).position(|w| w == find).unwrap() + after;
        out[at..at + bytes.len()].copy_from_slice(bytes);
        let page = out[..at].windows(4).rposition(|w| w == b"OggS").unwrap();
        let segments = usize::from(out[page + 26]);
        let body: usize =
            out[page + 27..page + 27 + segments].iter().map(|&n| usize::from(n)).sum();
        let end = page + 27 + segments + body;
        out[page + 22..page + 26].fill(0);
        let crc = page_crc(&out[page..end]);
        out[page + 22..page + 26].copy_from_slice(&crc.to_le_bytes());
        out
    }

    /// A damaged header names lengths of gigabytes: the track is left out before the decoder asks for that memory (which
    /// ends the game, with no error to catch).
    #[test]
    fn a_track_whose_header_asks_for_more_than_it_holds_is_not_played() {
        let dir = tempfile::tempdir().unwrap();
        let good = tone(22_050, &[(500.0, 200)]);
        let path = dir.path().join("t.ogg");
        std::fs::write(&path, &good).unwrap();
        open(&path).unwrap();
        let huge = 0xFFFF_FFF0_u32.to_le_bytes();
        let codebook = b"\x05vorbis";
        for (what, bytes) in [
            ("vendor length", patched(&good, b"\x03vorbis", 7, &huge)),
            // After the vendor's name, which starts with its own length.
            ("comment count", {
                let at = good.windows(7).position(|w| w == b"\x03vorbis").unwrap() + 7;
                let vendor = u32::from_le_bytes(good[at..at + 4].try_into().unwrap());
                patched(&good, b"\x03vorbis", 11 + vendor as usize, &huge)
            }),
            // The first codebook, after the count: its sync, 2 bytes of dimensions, 3 of entries.
            ("codebook", patched(&good, codebook, 8 + 3, &[0xFF; 5])),
        ] {
            std::fs::write(&path, &bytes).unwrap();
            let why = open(&path).err().unwrap_or_default();
            assert!(why.contains("header"), "{what}: {why:?}");
        }
    }
}
