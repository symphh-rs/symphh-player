//! Audio output. The device stream lives on its own thread (it is not `Send`
//! on every platform); the `rodio::Player` handle is used from the UI thread.

use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};

/// The most recent audio handed to the output, for the visualiser.
#[derive(Default)]
struct Recent {
    /// Mono samples, newest last.
    samples: VecDeque<f32>,
    rate: u32,
}

/// How much recent audio is kept: enough for one spectrum.
const RECENT: usize = 8192;

/// Passes audio through untouched while copying it (mixed to mono) into `Recent`.
struct Tap<S> {
    source: S,
    recent: Arc<Mutex<Recent>>,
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
                recent.rate = self.source.sample_rate().get();
                if recent.samples.len() >= RECENT {
                    recent.samples.pop_front();
                }
                recent.samples.push_back(mono);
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

pub struct Player {
    inner: rodio::Player,
    recent: Arc<Mutex<Recent>>,
}

impl Player {
    /// Open the default output device.
    pub fn open() -> Result<Self> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("audio-output".into()).spawn(move || {
            match rodio::DeviceSinkBuilder::open_default_sink() {
                Ok(mut sink) => {
                    sink.log_on_drop(false);
                    let _ = tx.send(Ok(rodio::Player::connect_new(sink.mixer())));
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
        let inner = rx.recv().context("audio thread stopped before it started")??;
        Ok(Self { inner, recent: Arc::default() })
    }

    fn start(&self, source: impl rodio::Source + Send + 'static) {
        self.inner.stop();
        if let Ok(mut recent) = self.recent.lock() {
            recent.samples.clear();
        }
        self.inner.append(Tap { source, recent: self.recent.clone(), frame: (0., 0) });
        self.inner.play();
    }

    pub fn play_file(&self, path: &Path) -> Result<()> {
        let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let decoder = rodio::Decoder::try_from(file)
            .map_err(|e| anyhow!("Can't play {}: {e}", path.display()))?;
        self.start(decoder);
        Ok(())
    }

    pub fn play_bytes(&self, bytes: Vec<u8>) -> Result<()> {
        self.start(decode(bytes)?);
        Ok(())
    }

    /// The latest mono audio and its sample rate, for the visualiser.
    pub fn recent(&self) -> (Vec<f32>, u32) {
        match self.recent.lock() {
            Ok(recent) => (recent.samples.iter().copied().collect(), recent.rate),
            Err(_) => (Vec::new(), 0),
        }
    }

    pub fn pause(&self) {
        self.inner.pause();
    }

    pub fn resume(&self) {
        self.inner.play();
    }

    pub fn stop(&self) {
        self.inner.stop();
    }

    /// True once the current track has played to its end (or nothing is loaded).
    pub fn finished(&self) -> bool {
        self.inner.empty()
    }

    pub fn position(&self) -> Duration {
        self.inner.get_pos()
    }

    pub fn seek(&self, to: Duration) -> Result<()> {
        self.inner.try_seek(to).map_err(|e| anyhow!("Can't seek in this track: {e}"))
    }

    /// 0.0..=1.0
    pub fn set_volume(&self, volume: f32) {
        self.inner.set_volume(volume.clamp(0., 1.));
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

    /// Two seconds of 16-bit mono silence-ish PCM as a WAV file.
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
    fn rejects_non_audio() {
        assert!(decode(b"<html>not audio</html>".to_vec()).is_err());
    }
}
