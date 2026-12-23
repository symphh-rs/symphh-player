//! Audio output and processing.
//!
//! Sound goes decoder → `Dsp` (levelling, equaliser, mono, balance, fades) →
//! `Tap` (copy for the visualiser) → one of two decks → the output device.
//! Two decks let one track fade out while the next fades in. The device
//! stream lives on its own thread (it is not `Send` on every platform); the
//! deck handles are used from the UI thread.

use std::cell::Cell;
use std::collections::VecDeque;
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow};
use serde::{Deserialize, Serialize};

/// Centre frequencies of the equaliser's ten bands, an octave apart.
pub const EQ_BANDS: [f32; 10] = [31., 62., 125., 250., 500., 1000., 2000., 4000., 8000., 16000.];
/// How far a band (or the pre-amp) can be raised or cut, in decibels.
pub const EQ_RANGE: f32 = 12.;

/// Named equaliser curves, in decibels per band.
pub const EQ_PRESETS: [(&str, [f32; 10]); 10] = [
    ("Flat", [0.; 10]),
    ("Bass boost", [6., 5., 4., 2., 0., 0., 0., 0., 0., 0.]),
    ("Bass cut", [-6., -5., -4., -2., 0., 0., 0., 0., 0., 0.]),
    ("Treble boost", [0., 0., 0., 0., 0., 0., 2., 4., 5., 6.]),
    ("Vocal", [-2., -2., -1., 1., 3., 4., 3., 1., 0., -1.]),
    ("Rock", [4., 3., 2., 0., -1., -1., 1., 2., 3., 4.]),
    ("Pop", [-1., 0., 2., 3., 3., 2., 0., -1., -1., -1.]),
    ("Jazz", [3., 2., 1., 2., -1., -1., 0., 1., 2., 3.]),
    ("Classical", [3., 2., 1., 0., 0., 0., -1., -1., 1., 2.]),
    ("Electronic", [5., 4., 1., 0., -2., 1., 0., 1., 4., 5.]),
];

/// Everything the processing stage can be told to do. Saved with the settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub eq_on: bool,
    /// Decibels per band, in `EQ_BANDS` order.
    pub eq: [f32; 10],
    /// Overall gain in decibels, applied whether or not the equaliser is on.
    pub preamp: f32,
    /// -1.0 (all left) to 1.0 (all right).
    pub balance: f32,
    /// Play both channels as their average.
    pub mono: bool,
}

impl Default for Effects {
    fn default() -> Self {
        Self { eq_on: false, eq: [0.; 10], preamp: 0., balance: 0., mono: false }
    }
}

fn db(decibels: f32) -> f32 {
    10f32.powf(decibels / 20.)
}

/// One peaking filter of the equaliser.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    /// A bell-shaped boost or cut of `gain` decibels around `hz`, about an octave wide.
    fn peaking(hz: f32, gain: f32, rate: f32) -> Self {
        let amount = 10f32.powf(gain / 40.);
        let w = 2. * std::f32::consts::PI * hz / rate;
        let alpha = w.sin() / (2. * 1.41);
        let a0 = 1. + alpha / amount;
        Self {
            b: [(1. + alpha * amount) / a0, -2. * w.cos() / a0, (1. - alpha * amount) / a0],
            a: [-2. * w.cos() / a0, (1. - alpha / amount) / a0],
            z: [0.; 2],
        }
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The effects every playing source reads, with a counter that says when they changed.
#[derive(Default)]
struct Shared {
    effects: Mutex<Effects>,
    version: AtomicU64,
}

/// A deck's fade: the level it is heading for (0.0..=1.0) and how many
/// seconds a full swing takes. Stored as bits so the audio thread never waits.
struct Fade {
    target: AtomicU32,
    seconds: AtomicU32,
}

impl Fade {
    fn new() -> Self {
        Self { target: AtomicU32::new(1f32.to_bits()), seconds: AtomicU32::new(0.1f32.to_bits()) }
    }

    fn set(&self, target: f32, seconds: f32) {
        self.seconds.store(seconds.max(0.005).to_bits(), Ordering::Relaxed);
        self.target.store(target.to_bits(), Ordering::Relaxed);
    }
}

/// Applies levelling, the equaliser, mono, balance and the deck's fade to a source.
struct Dsp<S> {
    source: S,
    shared: Arc<Shared>,
    fade: Arc<Fade>,
    /// This track's own gain (volume levelling), as a multiplier.
    track_gain: f32,
    /// The fade level right now.
    level: f32,
    seen: u64,
    effects: Effects,
    /// The stream layout the filters were built for.
    layout: (u16, u32),
    /// Per channel, the active band filters.
    filters: Vec<Vec<Biquad>>,
    /// One processed frame waiting to be handed out, and how much of it has been.
    frame: Vec<f32>,
    given: usize,
}

impl<S: rodio::Source> Dsp<S> {
    fn new(source: S, shared: Arc<Shared>, fade: Arc<Fade>, gain_db: f32, start_level: f32) -> Self {
        Self {
            source,
            shared,
            fade,
            track_gain: db(gain_db),
            level: start_level,
            // Guaranteed to differ, so the first frame loads the effects.
            seen: u64::MAX,
            effects: Effects::default(),
            layout: (0, 0),
            filters: Vec::new(),
            frame: Vec::new(),
            given: 0,
        }
    }

    fn rebuild_filters(&mut self) {
        let (channels, rate) = self.layout;
        let bands: Vec<Biquad> = if self.effects.eq_on {
            EQ_BANDS
                .iter()
                .zip(self.effects.eq)
                // Leave out flat bands and ones above what this sample rate can carry.
                .filter(|(hz, gain)| gain.abs() > 0.05 && **hz < rate as f32 * 0.45)
                .map(|(hz, gain)| Biquad::peaking(*hz, gain, rate as f32))
                .collect()
        } else {
            Vec::new()
        };
        self.filters = vec![bands; channels as usize];
    }

    /// Read and process the next frame (one sample per channel). False at the end.
    fn fill(&mut self) -> bool {
        let channels = self.source.channels().get();
        let rate = self.source.sample_rate().get();
        self.frame.clear();
        for _ in 0..channels {
            match self.source.next() {
                Some(sample) => self.frame.push(sample),
                None if self.frame.is_empty() => return false,
                None => self.frame.push(0.),
            }
        }
        self.given = 0;

        // Pick up changed settings; never wait for the UI thread to finish writing them.
        let version = self.shared.version.load(Ordering::Relaxed);
        let mut rebuild = (channels, rate) != self.layout;
        if version != self.seen {
            if let Ok(effects) = self.shared.effects.try_lock() {
                rebuild |= effects.eq_on != self.effects.eq_on || effects.eq != self.effects.eq;
                self.effects = effects.clone();
                self.seen = version;
            }
        }
        if rebuild {
            self.layout = (channels, rate);
            self.rebuild_filters();
        }

        let gain = self.track_gain * db(self.effects.preamp);
        for (sample, bands) in self.frame.iter_mut().zip(&mut self.filters) {
            *sample *= gain;
            for band in bands {
                *sample = band.run(*sample);
            }
        }
        if self.effects.mono && channels > 1 {
            let mean = self.frame.iter().sum::<f32>() / channels as f32;
            self.frame.fill(mean);
        }
        if channels == 2 && self.effects.balance != 0. {
            let balance = self.effects.balance.clamp(-1., 1.);
            self.frame[0] *= (1. - balance).min(1.);
            self.frame[1] *= (1. + balance).min(1.);
        }

        // Move the fade level towards its target at the deck's pace.
        let target = f32::from_bits(self.fade.target.load(Ordering::Relaxed));
        if self.level != target {
            let step = 1. / (f32::from_bits(self.fade.seconds.load(Ordering::Relaxed)) * rate as f32);
            self.level = if self.level < target { (self.level + step).min(target) } else { (self.level - step).max(target) };
        }
        for sample in &mut self.frame {
            *sample = (*sample * self.level).clamp(-1., 1.);
        }
        true
    }
}

impl<S: rodio::Source> Iterator for Dsp<S> {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if self.given >= self.frame.len() && !self.fill() {
            return None;
        }
        self.given += 1;
        Some(self.frame[self.given - 1])
    }
}

impl<S: rodio::Source> rodio::Source for Dsp<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.source.current_span_len()
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.source.channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.source.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.frame.clear();
        self.given = 0;
        for bands in &mut self.filters {
            bands.iter_mut().for_each(|band| band.z = [0.; 2]);
        }
        self.source.try_seek(pos)
    }
}

/// The most recent audio handed to the output, for the visualiser.
#[derive(Default)]
struct Recent {
    /// Mono samples, newest last.
    samples: VecDeque<f32>,
    rate: u32,
    /// Which source is writing: the newest one that has started producing sound.
    owner: u64,
}

/// How much recent audio is kept: enough for one bass spectrum.
const RECENT: usize = 8192;

/// Passes audio through untouched while copying it (mixed to mono) into `Recent`.
struct Tap<S> {
    source: S,
    recent: Arc<Mutex<Recent>>,
    /// This source's number; later sources have higher ones.
    id: u64,
    /// Running sum and count of the current frame's channels.
    frame: (f32, u16),
}

impl<S: rodio::Source> Iterator for Tap<S> {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.source.next()?;
        let channels = self.source.channels().get();
        self.frame.0 += sample;
        self.frame.1 += 1;
        if self.frame.1 >= channels {
            let mono = self.frame.0 / channels as f32;
            self.frame = (0., 0);
            // Never wait on the UI thread from the audio thread: skip if it is reading.
            if let Ok(mut recent) = self.recent.try_lock() {
                // During a crossfade two sources play; only the newer one is shown.
                if self.id >= recent.owner {
                    recent.owner = self.id;
                    recent.rate = self.source.sample_rate().get();
                    if recent.samples.len() >= RECENT {
                        recent.samples.pop_front();
                    }
                    recent.samples.push_back(mono);
                }
            }
        }
        Some(sample)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.source.size_hint()
    }
}

impl<S: rodio::Source> rodio::Source for Tap<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.source.current_span_len()
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.source.channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.source.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.frame = (0., 0);
        self.source.try_seek(pos)
    }
}

/// Decoded audio, ready to hand to the player.
pub struct Audio(Box<dyn rodio::Source + Send>);

impl Audio {
    pub fn from_file(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let decoder =
            rodio::Decoder::try_from(file).map_err(|e| anyhow!("Can't play {}: {e}", path.display()))?;
        Ok(Self(Box::new(decoder)))
    }

    /// Audio held in memory (a downloaded track), with seeking enabled.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        Ok(Self(Box::new(decode(bytes)?)))
    }
}

struct Deck {
    player: rodio::Player,
    fade: Arc<Fade>,
}

pub struct Player {
    decks: [Deck; 2],
    /// The deck carrying the current track.
    active: Cell<usize>,
    /// A deck that is fading out, and when to silence it for good.
    retiring: Cell<Option<(usize, Instant)>>,
    recent: Arc<Mutex<Recent>>,
    shared: Arc<Shared>,
    /// Numbers sources as they start, for `Recent::owner`.
    started: Cell<u64>,
    /// The number of the source that was last told to play.
    current: Cell<u64>,
    speed: Cell<f32>,
}

impl Player {
    /// Open the default output device.
    pub fn open() -> Result<Self> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("audio-output".into()).spawn(move || {
            match rodio::DeviceSinkBuilder::open_default_sink() {
                Ok(mut sink) => {
                    sink.log_on_drop(false);
                    let decks =
                        [rodio::Player::connect_new(sink.mixer()), rodio::Player::connect_new(sink.mixer())];
                    let _ = tx.send(Ok(decks));
                    // Keep the device open for the life of the app.
                    loop {
                        std::thread::park();
                    }
                }
                Err(err) => {
                    let _ = tx.send(Err(anyhow!("No audio output device: {err}")));
                }
            }
        })?;
        let [first, second] = rx.recv().context("audio thread stopped before it started")??;
        Ok(Self::with_decks(first, second))
    }

    fn with_decks(first: rodio::Player, second: rodio::Player) -> Self {
        Self {
            decks: [
                Deck { player: first, fade: Arc::new(Fade::new()) },
                Deck { player: second, fade: Arc::new(Fade::new()) },
            ],
            active: Cell::new(0),
            retiring: Cell::new(None),
            recent: Arc::default(),
            shared: Arc::default(),
            started: Cell::new(0),
            current: Cell::new(0),
            speed: Cell::new(1.),
        }
    }

    fn deck(&self) -> &Deck {
        &self.decks[self.active.get()]
    }

    /// Wrap decoded audio in the processing chain for one deck.
    fn chain(&self, audio: Audio, deck: usize, gain_db: f32, start_level: f32) -> impl rodio::Source + Send + 'static {
        self.started.set(self.started.get() + 1);
        Tap {
            source: Dsp::new(audio.0, self.shared.clone(), self.decks[deck].fade.clone(), gain_db, start_level),
            recent: self.recent.clone(),
            id: self.started.get(),
            frame: (0., 0),
        }
    }

    /// Start a track now, replacing whatever plays. With `crossfade` seconds
    /// above zero and something playing, the old track fades out underneath
    /// the new one instead of being cut. `gain_db` is the track's levelling gain.
    pub fn play(&self, audio: Audio, gain_db: f32, crossfade: f32) {
        let old = self.active.get();
        let blend = crossfade > 0. && !self.decks[old].player.empty() && !self.decks[old].player.is_paused();
        if blend {
            let new = 1 - old;
            self.decks[new].player.stop();
            self.decks[new].fade.set(1., crossfade);
            self.decks[old].fade.set(0., crossfade);
            self.retiring.set(Some((old, Instant::now() + Duration::from_secs_f32(crossfade + 0.1))));
            self.decks[new].player.append(self.chain(audio, new, gain_db, 0.));
            self.decks[new].player.play();
            self.active.set(new);
        } else {
            for deck in &self.decks {
                deck.player.stop();
            }
            self.retiring.set(None);
            if let Ok(mut recent) = self.recent.lock() {
                recent.samples.clear();
            }
            self.deck().fade.set(1., 0.05);
            self.deck().player.append(self.chain(audio, old, gain_db, 1.));
            self.deck().player.play();
        }
        self.current.set(self.started.get());
    }

    /// Line a track up to follow the current one with no gap.
    pub fn queue(&self, audio: Audio, gain_db: f32) {
        let deck = self.active.get();
        self.decks[deck].player.append(self.chain(audio, deck, gain_db, 1.));
    }

    /// How many tracks the current deck holds: the playing one plus any queued.
    pub fn loaded(&self) -> usize {
        self.deck().player.len()
    }

    /// Housekeeping, called regularly: silences a deck once its fade-out is done.
    pub fn poll(&self) {
        if let Some((deck, when)) = self.retiring.get() {
            if Instant::now() >= when {
                self.decks[deck].player.stop();
                self.decks[deck].fade.set(1., 0.05);
                self.retiring.set(None);
            }
        }
    }

    /// Change what the processing stage does. Takes effect within a frame.
    pub fn set_effects(&self, effects: &Effects) {
        if let Ok(mut current) = self.shared.effects.lock() {
            *current = effects.clone();
        }
        self.shared.version.fetch_add(1, Ordering::Relaxed);
    }

    /// The latest mono audio and its sample rate, for the visualiser.
    pub fn recent(&self) -> (Vec<f32>, u32) {
        match self.recent.lock() {
            Ok(recent) => (recent.samples.iter().copied().collect(), recent.rate),
            Err(_) => (Vec::new(), 0),
        }
    }

    /// Glide the current track's level to `target` (0.0..=1.0) over `seconds`.
    pub fn fade_to(&self, target: f32, seconds: f32) {
        self.deck().fade.set(target, seconds);
    }

    pub fn pause(&self) {
        for deck in &self.decks {
            deck.player.pause();
        }
    }

    pub fn resume(&self) {
        // Only the current deck (and a deck still fading out) has anything to resume.
        for deck in &self.decks {
            deck.player.play();
        }
    }

    pub fn stop(&self) {
        for deck in &self.decks {
            deck.player.stop();
        }
        self.retiring.set(None);
    }

    /// True once the current track has played to its end (or nothing is loaded).
    pub fn finished(&self) -> bool {
        self.deck().player.empty()
    }

    /// How far into the track playback is. (The deck counts in played time,
    /// which runs faster or slower than the track when the speed is not 1.)
    pub fn position(&self) -> Duration {
        // Until a new track's first sound, the deck still tells where the one
        // before it was.
        if self.recent.lock().is_ok_and(|recent| recent.owner < self.current.get()) {
            return Duration::ZERO;
        }
        self.deck().player.get_pos().mul_f32(self.speed.get())
    }

    /// Jump to a point in the track.
    pub fn seek(&self, to: Duration) -> Result<()> {
        self.deck()
            .player
            .try_seek(to.div_f32(self.speed.get()))
            .map_err(|e| anyhow!("Can't seek in this track: {e}"))
    }

    /// 0.0..=1.0
    pub fn set_volume(&self, volume: f32) {
        for deck in &self.decks {
            deck.player.set_volume(volume.clamp(0., 1.));
        }
    }

    /// Playback speed, 1.0 being normal. Pitch moves with it.
    pub fn set_speed(&self, speed: f32) {
        let speed = speed.clamp(0.25, 4.);
        self.speed.set(speed);
        for deck in &self.decks {
            deck.player.set_speed(speed);
        }
    }
}

/// Decode audio held in memory (a downloaded track), with seeking enabled.
fn decode(bytes: Vec<u8>) -> Result<rodio::Decoder<Cursor<Vec<u8>>>> {
    let len = bytes.len() as u64;
    rodio::Decoder::builder()
        .with_data(Cursor::new(bytes))
        .with_byte_len(len)
        .with_seekable(true)
        .build()
        .map_err(|e| anyhow!("Can't play this track: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source as _;
    use std::num::NonZero;

    /// Two seconds of 16-bit mono PCM as a WAV file.
    fn wav() -> Vec<u8> {
        let (rate, secs) = (8000u32, 2u32);
        let data_len = rate * secs * 2;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend((0..rate * secs).flat_map(|i| ((i % 100) as i16).to_le_bytes()));
        out
    }

    #[test]
    fn decodes_and_seeks_downloaded_audio() {
        let mut decoder = decode(wav()).unwrap();
        assert_eq!(decoder.total_duration(), Some(Duration::from_secs(2)));
        decoder.try_seek(Duration::from_secs(1)).unwrap();
        assert_eq!(decoder.count(), 8000, "one second of samples left after seeking to 1s");
    }

    #[test]
    fn a_new_song_starts_at_zero_even_before_it_sounds() {
        let (first, mut sound) = rodio::Player::new();
        let (second, _silent) = rodio::Player::new();
        let player = Player::with_decks(first, second);
        let song = || Audio::from_bytes(wav()).unwrap();
        player.play(song(), 0., 0.);
        sound.by_ref().take(12_000).for_each(drop);
        assert!(player.position() > Duration::from_millis(500), "{:?}", player.position());
        // The next one takes a moment to load; the output goes on without it.
        player.stop();
        sound.by_ref().take(4_000).for_each(drop);
        assert!(player.finished());
        player.play(song(), 0., 0.);
        assert_eq!(player.position(), Duration::ZERO, "not where the last one was");
        sound.by_ref().take(12_000).for_each(drop);
        assert!(player.position() > Duration::from_millis(500), "and then it counts: {:?}", player.position());
        // One lined up behind it changes nothing yet.
        let before = player.position();
        player.queue(song(), 0.);
        assert_eq!(player.position(), before);
    }

    #[test]
    fn rejects_non_audio() {
        assert!(decode(b"<html>not audio</html>".to_vec()).is_err());
    }

    const RATE: u32 = 44_100;

    /// One second of a tone, on `channels` channels.
    fn tone(hz: f32, channels: u16) -> rodio::buffer::SamplesBuffer {
        let samples: Vec<f32> = (0..RATE)
            .flat_map(|i| {
                let value = 0.2 * (2. * std::f32::consts::PI * hz * i as f32 / RATE as f32).sin();
                std::iter::repeat_n(value, channels as usize)
            })
            .collect();
        rodio::buffer::SamplesBuffer::new(NonZero::new(channels).unwrap(), NonZero::new(RATE).unwrap(), samples)
    }

    /// Run a tone through the processing stage and return what comes out.
    fn process(hz: f32, channels: u16, effects: Effects, gain_db: f32) -> Vec<f32> {
        let shared = Arc::new(Shared::default());
        *shared.effects.lock().unwrap() = effects;
        Dsp::new(tone(hz, channels), shared, Arc::new(Fade::new()), gain_db, 1.).collect()
    }

    /// Loudest sample in the second half, once filters have settled.
    fn peak(samples: &[f32]) -> f32 {
        samples[samples.len() / 2..].iter().fold(0f32, |m, v| m.max(v.abs()))
    }

    #[test]
    fn untouched_settings_pass_sound_through() {
        let out = process(1000., 2, Effects::default(), 0.);
        let original: Vec<f32> = tone(1000., 2).collect();
        assert_eq!(out.len(), original.len());
        assert!(out.iter().zip(&original).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    #[test]
    fn equaliser_changes_its_band_and_leaves_others() {
        let mut eq = [0.; 10];
        eq[5] = 12.; // the 1 kHz band
        let boosted = Effects { eq_on: true, eq, ..Effects::default() };
        // +12 dB is about four times the amplitude at the band's centre.
        let at_centre = peak(&process(1000., 1, boosted.clone(), 0.)) / 0.2;
        assert!((3.6..4.3).contains(&at_centre), "1 kHz gain {at_centre}");
        let far_away = peak(&process(60., 1, boosted.clone(), 0.)) / 0.2;
        assert!((0.95..1.1).contains(&far_away), "60 Hz gain {far_away}");
        // Switched off, the same curve does nothing.
        let off = Effects { eq_on: false, ..boosted };
        assert!((peak(&process(1000., 1, off, 0.)) / 0.2 - 1.).abs() < 0.01);
    }

    #[test]
    fn gains_balance_and_mono() {
        // -6 dB of levelling plus -6 dB of pre-amp is a quarter of the amplitude.
        let quiet = process(1000., 1, Effects { preamp: -6.02, ..Effects::default() }, -6.02);
        assert!((peak(&quiet) / 0.2 - 0.25).abs() < 0.01);
        // Loud settings never push samples past full scale.
        let loud = process(1000., 1, Effects { preamp: 12., ..Effects::default() }, 12.);
        assert!(peak(&loud) <= 1.);

        let left_only = process(1000., 2, Effects { balance: -1., ..Effects::default() }, 0.);
        let (left, right): (Vec<f32>, Vec<f32>) = left_only.chunks(2).map(|f| (f[0], f[1])).unzip();
        assert!(peak(&left) > 0.19 && peak(&right) == 0.);

        // Mono: a signal on one side only comes out equally on both, at half level.
        let shared = Arc::new(Shared::default());
        shared.effects.lock().unwrap().mono = true;
        let one_sided: Vec<f32> = (0..2000).flat_map(|_| [0.4, 0.]).collect();
        let source =
            rodio::buffer::SamplesBuffer::new(NonZero::new(2).unwrap(), NonZero::new(RATE).unwrap(), one_sided);
        let out: Vec<f32> = Dsp::new(source, shared, Arc::new(Fade::new()), 0., 1.).collect();
        assert!(out.iter().all(|v| (v - 0.2).abs() < 1e-6));
    }

    #[test]
    fn fades_in_at_the_decks_pace() {
        let fade = Arc::new(Fade::new());
        fade.set(1., 0.5);
        let out: Vec<f32> =
            Dsp::new(tone(1000., 1), Arc::new(Shared::default()), fade, 0., 0.).collect();
        let loudest = |range: std::ops::Range<usize>| out[range].iter().fold(0f32, |m, v| m.max(v.abs()));
        // Silent at the start, about half way after a quarter second, full after half a second.
        assert!(loudest(0..200) < 0.01);
        let quarter = loudest(RATE as usize / 4 - 200..RATE as usize / 4 + 200);
        assert!((0.08..0.12).contains(&quarter), "{quarter}");
        assert!(loudest(RATE as usize * 3 / 4..RATE as usize) > 0.19);
    }
}
