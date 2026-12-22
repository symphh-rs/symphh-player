//! Music sources. Each kind turns a `SourceConfig` into tracks for the library
//! and knows how to fetch audio and covers. Everything here blocks: call it
//! from a background thread.

pub mod jellyfin;
pub mod coverart;
pub mod local;
pub mod lrclib;
pub mod subsonic;
pub mod translate;

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};

use crate::config::{SourceConfig, SourceKind};
use crate::library::{Locator, Track};

/// The kinds of server the Add server form offers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ServerKind {
    Subsonic,
    Jellyfin,
}

/// Check the address and sign-in. Returns the source to save and its secret.
/// The password is used once here and never stored.
pub fn connect(kind: ServerKind, id: &str, url: &str, username: &str, password: &str) -> Result<(SourceKind, String)> {
    let url = normalize_url(url)?;
    let username = username.trim();
    if username.is_empty() {
        bail!("Enter a username");
    }
    if password.is_empty() {
        bail!("Enter a password");
    }
    match kind {
        ServerKind::Subsonic => {
            let credentials = subsonic::Credentials::from_password(password);
            subsonic::Client::new(&url, username, credentials.clone()).ping()?;
            Ok((SourceKind::Subsonic { url, username: username.to_string() }, credentials.to_secret()))
        }
        ServerKind::Jellyfin => {
            let (user_id, token) = jellyfin::sign_in(&url, id, username, password)?;
            Ok((SourceKind::Jellyfin { url, username: username.to_string(), user_id }, token))
        }
    }
}

/// Fetch every track of a source.
pub fn sync(source: &SourceConfig) -> Result<Vec<Track>> {
    match &source.kind {
        SourceKind::Local { path } => local::scan(&source.id, path),
        SourceKind::Subsonic { url, username } => {
            subsonic::Client::for_source(&source.id, url, username)?.all_tracks(&source.id)
        }
        SourceKind::Jellyfin { url, user_id, .. } => {
            jellyfin::Client::for_source(&source.id, url, user_id)?.all_tracks(&source.id)
        }
    }
}

/// Download a remote track's audio.
pub fn download(source: &SourceConfig, locator: &Locator) -> Result<Vec<u8>> {
    match (&source.kind, locator) {
        (SourceKind::Subsonic { url, username }, Locator::Subsonic(id)) => {
            subsonic::Client::for_source(&source.id, url, username)?.download(id)
        }
        (SourceKind::Jellyfin { url, user_id, .. }, Locator::Jellyfin(id)) => {
            jellyfin::Client::for_source(&source.id, url, user_id)?.download(id)
        }
        _ => bail!("This track does not belong to its source any more. Rescan the source."),
    }
}

/// Lyrics for a track as text (LRC when timed), or `None` if there are none.
/// The track's own source is asked first; with `online`, LRCLIB is the fallback.
pub fn lyrics(source: &SourceConfig, track: &Track, online: bool) -> Result<Option<String>> {
    let own = match (&source.kind, &track.locator) {
        (SourceKind::Local { .. }, Locator::File(path)) => local::lyrics(path),
        (SourceKind::Subsonic { url, username }, Locator::Subsonic(id)) => {
            subsonic::Client::for_source(&source.id, url, username)?.lyrics(id)?
        }
        (SourceKind::Jellyfin { url, user_id, .. }, Locator::Jellyfin(id)) => {
            jellyfin::Client::for_source(&source.id, url, user_id)?.lyrics(id)?
        }
        _ => None,
    };
    if own.is_some() || !online {
        return Ok(own);
    }
    // Multi-artist tags ("A; B, C") rarely match; LRCLIB knows the first artist.
    let artist = track.artist.split([';', ',']).next().unwrap_or(&track.artist).trim();
    Ok(lrclib::lyrics(&track.title, artist, &track.album, track.secs))
}

/// English for a track's lyrics, asked for by the user. First an English
/// version of the song's lyrics by name (LRCLIB), when one lines up with the
/// original and really is English; otherwise a machine translation
/// (MyMemory). `machine_only` skips the lookup by name.
pub fn english(
    track: &Track,
    original: &[crate::library::LyricLine],
    language: &str,
    machine_only: bool,
) -> Result<translate::Translation> {
    let texts: Vec<String> = original.iter().map(|l| l.text.clone()).collect();
    // A translation done before costs nothing; use it without looking further.
    if let Some(done) = translate::cached(&texts, language) {
        return Ok(done);
    }
    if !machine_only {
        let artist = track.artist.split([';', ',']).next().unwrap_or(&track.artist).trim();
        for version in lrclib::english_versions(&track.title, artist, track.secs) {
            let aligned = crate::library::align(original, &crate::library::parse_lyrics(&version));
            // Some "English" entries are the same lyrics in Latin letters; skip those.
            if let Some(lines) = aligned.filter(|lines| translate::is_real_english(&texts, lines)) {
                return Ok(translate::Translation { lines, from_lyrics: true, cut_short: false });
            }
        }
    }
    translate::translate(&texts, language)
}

/// Download covers `(server cover id, destination)` for a remote source.
/// Failures are logged and skipped: a missing cover is not an error.
pub fn fetch_covers(source: &SourceConfig, covers: &[(String, PathBuf)]) -> Result<()> {
    enum Remote {
        Subsonic(subsonic::Client),
        Jellyfin(jellyfin::Client),
    }
    let remote = match &source.kind {
        SourceKind::Local { .. } => return Ok(()),
        SourceKind::Subsonic { url, username } => {
            Remote::Subsonic(subsonic::Client::for_source(&source.id, url, username)?)
        }
        SourceKind::Jellyfin { url, user_id, .. } => {
            Remote::Jellyfin(jellyfin::Client::for_source(&source.id, url, user_id)?)
        }
    };
    // A few downloads at a time: quick, without hammering the server.
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4.min(covers.len()) {
            scope.spawn(|| {
                while let Some((cover_id, dest)) = covers.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let result = match &remote {
                        Remote::Subsonic(c) => c.cover(cover_id),
                        Remote::Jellyfin(c) => c.cover(cover_id),
                    }
                    .and_then(|bytes| write_atomically(dest, &bytes));
                    if let Err(err) = result {
                        log::warn!("cover {cover_id} not fetched: {err}");
                    }
                }
            });
        }
    });
    Ok(())
}

/// Where an album's online-fetched cover is cached.
pub fn online_cover_path(artist: &str, album: &str) -> Result<PathBuf> {
    cover_path(&format!("online\n{}\n{}", artist.to_lowercase(), album.to_lowercase()))
}

/// Look an album's cover up online and cache it at `dest`. When nothing is
/// found, an empty `.none` marker is left so it isn't asked for again.
pub fn fetch_online_cover(artist: &str, album: &str, dest: &Path) -> bool {
    match coverart::fetch(artist, album) {
        Some(bytes) => write_atomically(dest, &bytes).is_ok(),
        None => {
            let _ = std::fs::write(dest.with_extension("none"), b"");
            false
        }
    }
}

fn write_atomically(dest: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = dest.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, dest)?;
    Ok(())
}

/// Where the cover with this key is cached. The file may not exist yet.
pub fn cover_path(key: &str) -> Result<PathBuf> {
    let dir = crate::config::cache_dir()?.join("covers");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir.join(format!("{:x}", md5::compute(key.as_bytes()))))
}

/// Tidy a server address. The scheme must be explicit so we never guess
/// plain http for someone's credentials.
pub fn normalize_url(input: &str) -> Result<String> {
    let url = input.trim().trim_end_matches('/');
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("Server address must start with https:// or http://");
    }
    if url.split_once("://").is_none_or(|(_, rest)| rest.is_empty()) {
        bail!("Server address is missing a host");
    }
    Ok(url.trim_end_matches("/rest").to_string())
}

/// Seconds since the Unix epoch for `YYYY-MM-DDTHH:MM:SS...` (taken as UTC).
pub(crate) fn parse_iso8601(s: &str) -> Option<i64> {
    let num = |range: std::ops::Range<usize>| s.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, min, sec) = (num(11..13).unwrap_or(0), num(14..16).unwrap_or(0), num(17..19).unwrap_or(0));
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + h * 3600 + min * 60 + sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_validates_urls() {
        assert_eq!(normalize_url(" https://m.example/ ").unwrap(), "https://m.example");
        assert_eq!(normalize_url("http://10.0.0.2:4533/rest").unwrap(), "http://10.0.0.2:4533");
        assert!(normalize_url("m.example").is_err());
        assert!(normalize_url("https://").is_err());
    }

    #[test]
    fn parses_dates() {
        assert_eq!(parse_iso8601("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso8601("2000-02-29T00:00:00Z"), Some(951782400));
        assert_eq!(parse_iso8601("2024-03-01T12:00:00.0000000Z"), Some(1709294400));
        assert_eq!(parse_iso8601("garbage"), None);
    }

    #[test]
    fn connect_validates_before_touching_the_network() {
        let err = |url, user, pass| connect(ServerKind::Jellyfin, "id", url, user, pass).err().unwrap().to_string();
        assert!(err("example.org", "u", "p").contains("https://"));
        assert_eq!(err("https://example.org", " ", "p"), "Enter a username");
        assert_eq!(err("https://example.org", "u", ""), "Enter a password");
    }
}
