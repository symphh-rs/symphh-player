//! Tells the operating system what is playing, and takes its media commands:
//! MPRIS on Linux (desktop shells, lock screens, `playerctl`, media keys),
//! Now Playing on macOS. On Windows it needs the window handle, which is not
//! wired up yet, so it stays off there.

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};

pub use souvlaki::{MediaControlEvent as Event, SeekDirection};

pub struct Media {
    controls: MediaControls,
    events: Receiver<MediaControlEvent>,
}

impl Media {
    /// Register with the system. `None` when the platform has no such service
    /// (or it is unreachable); the app works the same without it.
    pub fn open() -> Option<Self> {
        let config = PlatformConfig { display_name: "symphh", dbus_name: "symphh", hwnd: None };
        let mut controls = MediaControls::new(config).inspect_err(|e| log::warn!("media controls: {e:?}")).ok()?;
        let (tx, events) = channel();
        controls
            .attach(move |event| {
                let _ = tx.send(event);
            })
            .inspect_err(|e| log::warn!("media controls: {e:?}"))
            .ok()?;
        Some(Self { controls, events })
    }

    /// Commands received since the last call.
    pub fn poll(&self) -> Vec<MediaControlEvent> {
        self.events.try_iter().collect()
    }

    pub fn set_track(&mut self, title: &str, artist: &str, album: &str, secs: u32, cover: Option<&Path>) {
        let cover_url = cover.map(|path| format!("file://{}", path.display()));
        let metadata = MediaMetadata {
            title: Some(title),
            artist: Some(artist),
            album: Some(album),
            duration: (secs > 0).then(|| Duration::from_secs(secs as u64)),
            cover_url: cover_url.as_deref(),
        };
        if let Err(err) = self.controls.set_metadata(metadata) {
            log::warn!("media metadata: {err:?}");
        }
    }

    /// `playing`: Some(true) playing, Some(false) paused, None stopped.
    pub fn set_state(&mut self, playing: Option<bool>, position: Duration) {
        let progress = Some(MediaPosition(position));
        let playback = match playing {
            Some(true) => MediaPlayback::Playing { progress },
            Some(false) => MediaPlayback::Paused { progress },
            None => MediaPlayback::Stopped,
        };
        if let Err(err) = self.controls.set_playback(playback) {
            log::warn!("media playback state: {err:?}");
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        // Only MPRIS reports volume; elsewhere this is a no-op.
        #[cfg(target_os = "linux")]
        let _ = self.controls.set_volume(volume as f64);
        #[cfg(not(target_os = "linux"))]
        let _ = volume;
    }
}
