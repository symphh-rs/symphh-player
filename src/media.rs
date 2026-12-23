//! Tells the operating system what is playing, and takes its media commands:
//! MPRIS on Linux (desktop shells, lock screens, `playerctl`, media keys),
//! Now Playing on macOS, and the system media controls on Windows, which are
//! tied to the app's window and so need its handle.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};

pub use souvlaki::{MediaControlEvent as Event, SeekDirection};

pub struct Media {
    controls: MediaControls,
    told: Option<Details>,
    events: Receiver<MediaControlEvent>,
}

/// The window's Win32 handle. `None` on other systems, which don't need one.
fn native_window(window: &gpui_kit::Window) -> Option<*mut std::ffi::c_void> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as *mut std::ffi::c_void),
        _ => None,
    }
}

impl Media {
    /// Register with the system. `None` when the platform has no such service
    /// (or it is unreachable); the app works the same without it.
    pub fn open(window: &gpui_kit::Window) -> Option<Self> {
        let hwnd = native_window(window);
        // On Windows the library insists on a window handle and panics
        // without one; do without media controls instead.
        if cfg!(windows) && hwnd.is_none() {
            log::warn!("media controls: no window handle");
            return None;
        }
        let config = PlatformConfig { display_name: "sympHH", dbus_name: "symphh", hwnd };
        let mut controls = MediaControls::new(config).inspect_err(|e| log::warn!("media controls: {e:?}")).ok()?;
        let (tx, events) = channel();
        controls
            .attach(move |event| {
                let _ = tx.send(event);
            })
            .inspect_err(|e| log::warn!("media controls: {e:?}"))
            .ok()?;
        Some(Self { controls, told: None, events })
    }

    /// Commands received since the last call.
    pub fn poll(&self) -> Vec<MediaControlEvent> {
        self.events.try_iter().collect()
    }

    /// Announce the current track. Does nothing when the system was already
    /// told: desktops load the cover again for every announcement.
    pub fn set_track(&mut self, title: &str, artist: &str, album: &str, secs: u32, cover: Option<&Path>) {
        let details = Details {
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            secs,
            cover: cover.map(Path::to_path_buf),
        };
        if !is_news(&mut self.told, details) {
            return;
        }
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

/// The track details the system was last told.
#[derive(Clone, Debug, PartialEq)]
struct Details {
    title: String,
    artist: String,
    album: String,
    secs: u32,
    cover: Option<PathBuf>,
}

/// Remember `now` as what the system was told. True when it is news.
fn is_news(told: &mut Option<Details>, now: Details) -> bool {
    if told.as_ref() == Some(&now) {
        return false;
    }
    *told = Some(now);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_is_announced_once() {
        let song = |title: &str, cover: Option<&str>| Details {
            title: title.into(),
            artist: "Artist".into(),
            album: "Album".into(),
            secs: 200,
            cover: cover.map(PathBuf::from),
        };
        let mut told = None;
        assert!(is_news(&mut told, song("One", None)));
        assert!(!is_news(&mut told, song("One", None)), "the same track again is not news");
        // A cover that is found while the track plays still has to get through.
        assert!(is_news(&mut told, song("One", Some("/covers/one"))));
        assert!(!is_news(&mut told, song("One", Some("/covers/one"))));
        assert!(is_news(&mut told, song("Two", None)));
        assert!(is_news(&mut told, song("One", Some("/covers/one"))), "going back is a change too");
    }
}
